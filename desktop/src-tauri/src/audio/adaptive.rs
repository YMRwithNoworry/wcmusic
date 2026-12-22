//! 在同一个 sink 内按帧对齐不同音质，避免重启播放时钟和空间音效。
use super::{MemorySource, StreamingSource};
use rodio::Source;
use rodio::source::{SeekError, UniformSourceIterator};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Audio = Box<dyn Source + Send>;

pub(crate) struct Candidate {
    source: Audio,
    first: VecDeque<f32>,
    stream: Option<Arc<super::StreamState>>,
    quality: usize,
}

// 部分脚本会把无损请求降级成 MP3。能识别时，按实际文件而非请求档位排序。
fn audio_quality(
    header: &[u8],
    length: Option<u64>,
    duration: Option<Duration>,
    requested: usize,
) -> usize {
    // 封面等 ID3 元数据也可能放在 FLAC 文件的开头。
    let mut audio = header;
    if header.starts_with(b"ID3") && header.len() >= 10 {
        let size = header[6..10]
            .iter()
            .fold(0usize, |n, b| (n << 7) | (b & 0x7f) as usize);
        audio = header.get(10 + size..).unwrap_or_default();
    }
    if audio.starts_with(b"fLaC") {
        return 2;
    }
    let mp3 = matches!(audio, [0xff, second, ..] if second & 0xe6 == 0xe2);
    if !mp3 {
        return requested;
    }
    match (length, duration) {
        (Some(bytes), Some(time)) if !time.is_zero() => {
            let kbps = bytes as f64 * 8.0 / time.as_secs_f64() / 1000.0;
            usize::from(kbps >= 224.0)
        }
        _ => requested.min(1),
    }
}

impl Candidate {
    pub fn streaming(source: StreamingSource, quality: usize) -> Self {
        let quality = {
            let state = super::lock(&source.stream.state);
            audio_quality(&state.buffer, state.total, source.total_duration(), quality)
        };
        Self {
            first: VecDeque::new(),
            stream: Some(source.abandon_handle()),
            source: Box::new(source),
            quality,
        }
    }

    pub fn memory(bytes: Vec<u8>, quality: usize) -> Result<Self, String> {
        let source = MemorySource::from_bytes(Arc::new(bytes))
            .map_err(|error| format!("无法解码音频：{error}"))?;
        let quality = audio_quality(
            &source.bytes,
            Some(source.bytes.len() as u64),
            source.total_duration(),
            quality,
        );
        Ok(Self {
            first: VecDeque::new(),
            stream: None,
            source: Box::new(source),
            quality,
        })
    }

    pub fn validate(&mut self) -> Result<(), String> {
        if self.source.channels() == 0 || self.source.sample_rate() == 0 {
            return Err("音频参数无效".into());
        }
        // 实际预读第一帧，避免让只能解析文件头的空响应抢先出声。
        let channels = self.source.channels();
        let mut first = VecDeque::new();
        for _ in 0..channels {
            let sample = self
                .source
                .next()
                .filter(|s| s.is_finite())
                .ok_or("音频缺少有效采样")?;
            first.push_back(sample);
        }
        self.first = first;
        Ok(())
    }

    fn prepare(mut self, rate: u32, channels: u16, frame: u64, count: usize) -> Option<Buffered> {
        if rate == 0
            || channels == 0
            || self.source.channels() == 0
            || self.source.sample_rate() == 0
        {
            return None;
        }
        if frame > 0 || self.source.sample_rate() != rate || self.source.channels() != channels {
            self.first.clear();
            let target = Duration::from_secs_f64(frame as f64 / rate as f64);
            self.source.try_seek(target).ok()?;
        }
        let mut audio = UniformSourceIterator::new(self.source, channels, rate);
        let mut buffer = self.first;
        buffer.extend(audio.by_ref().take(count.saturating_sub(buffer.len())));
        if buffer.len() != count || !buffer.iter().all(|s| s.is_finite()) {
            return None;
        }
        Some(Buffered {
            audio,
            buffer,
            frame,
            quality: self.quality,
            stream: self.stream,
        })
    }
}

struct Buffered {
    stream: Option<Arc<super::StreamState>>,
    audio: UniformSourceIterator<Audio>,
    buffer: VecDeque<f32>,
    frame: u64,
    quality: usize,
}

impl Buffered {
    fn next(&mut self) -> Option<f32> {
        self.buffer.pop_front().or_else(|| self.audio.next())
    }
}

pub(crate) struct Upgrades {
    frame: AtomicU64,
    quality: AtomicUsize,
    rate: u32,
    channels: u16,
    duration: Option<Duration>,
    stopped: AtomicBool,
    active_stream: Mutex<Option<Arc<super::StreamState>>>,
    pending: Mutex<Option<Buffered>>,
}

impl Upgrades {
    pub fn wants(&self, quality: usize) -> bool {
        !self.stopped.load(Ordering::Acquire) && quality > self.quality()
    }

    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(stream) = self
            .active_stream
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            stream.abandon();
        }
    }

    pub fn quality(&self) -> usize {
        self.quality.load(Ordering::Acquire)
    }

    // 在下载线程完成定位、重采样和预读。播放线程只消费已经对齐的样本。
    pub fn offer(&self, candidate: Candidate) {
        if !self.wants(candidate.quality) {
            return;
        }
        if let (Some(old), Some(new)) = (self.duration, candidate.source.total_duration())
            && old.abs_diff(new) > Duration::from_secs(2)
        {
            return;
        }
        // 已有声音时先等替换文件下载完整，避免切换后因网络停顿。
        if let Some(stream) = &candidate.stream {
            let mut state = super::lock(stream);
            while !state.finished {
                let (next, _) = stream
                    .ready
                    .wait_timeout(state, Duration::from_millis(100))
                    .unwrap_or_else(|e| e.into_inner());
                state = next;
                if self.quality() >= candidate.quality || self.stopped.load(Ordering::Acquire) {
                    return;
                }
            }
            if state.error.is_some() || state.total.is_some_and(|n| n != state.buffer.len() as u64)
            {
                return;
            }
        }
        let frame = self.frame.load(Ordering::Acquire);
        let count = (self.rate as usize / 4).max(1) * self.channels as usize;
        let Some(mut next) = candidate.prepare(self.rate, self.channels, frame, count) else {
            return;
        };
        // 慢速定位（如 FLAC 从头解码）期间旧音频继续播放，后台追到最新帧。
        loop {
            let now = self.frame.load(Ordering::Acquire);
            if now < next.frame
                || self.stopped.load(Ordering::Acquire)
                || next.quality <= self.quality()
            {
                return;
            }
            if now - next.frame < (self.rate / 10).max(1) as u64 {
                break;
            }
            let skip = (now - next.frame).saturating_mul(self.channels as u64);
            for _ in 0..skip {
                if next.next().is_none() {
                    return;
                }
            }
            next.frame = now;
            while next.buffer.len() < count {
                let Some(sample) = next.audio.next() else {
                    return;
                };
                next.buffer.push_back(sample);
            }
        }
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if next.quality > self.quality()
            && pending.as_ref().is_none_or(|p| p.quality < next.quality)
        {
            *pending = Some(next);
        }
    }
}

pub(crate) struct AdaptiveSource {
    active: Buffered,
    updates: Arc<Upgrades>,
    incoming: Option<Buffered>,
    fade_frames: u64,
    channel: u16,
}

impl AdaptiveSource {
    pub fn new(first: Candidate) -> Option<Self> {
        let rate = first.source.sample_rate();
        let channels = first.source.channels();
        let duration = first.source.total_duration();
        let quality = first.quality;
        let active = first.prepare(rate, channels, 0, channels as usize)?;
        Some(Self {
            updates: Arc::new(Upgrades {
                frame: AtomicU64::new(0),
                quality: AtomicUsize::new(quality),
                rate,
                channels,
                duration,
                stopped: AtomicBool::new(false),
                active_stream: Mutex::new(active.stream.clone()),
                pending: Mutex::new(None),
            }),
            active,
            incoming: None,
            fade_frames: (rate as u64 / 25).max(1),
            channel: 0,
        })
    }

    pub fn updates(&self) -> Arc<Upgrades> {
        self.updates.clone()
    }

    fn begin_fade(&mut self) {
        let Ok(mut pending) = self.updates.pending.try_lock() else {
            return;
        };
        let Some(mut next) = pending.take() else {
            return;
        };
        let Some(delta) = self.active.frame.checked_sub(next.frame) else {
            return;
        };
        let channels = self.updates.channels as u64;
        if next.quality <= self.active.quality
            || delta.saturating_add(self.fade_frames) > next.buffer.len() as u64 / channels
        {
            return;
        }
        next.buffer.drain(..(delta * channels) as usize);
        next.frame = self.active.frame;
        self.incoming = Some(next);
    }
}

impl Iterator for AdaptiveSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.channel == 0 && self.incoming.is_none() && self.active.frame % 128 == 0 {
            self.begin_fade();
        }
        let mut sample = self.active.next();
        if let Some(next) = self.incoming.as_mut() {
            let mix = (self.active.frame - next.frame + 1) as f32 / self.fade_frames as f32;
            let new = next.next()?;
            sample = Some(sample.map_or(new, |old| old + (new - old) * mix));
        }
        self.channel += 1;
        if self.channel == self.updates.channels {
            self.channel = 0;
            self.active.frame += 1;
            if self
                .incoming
                .as_ref()
                .is_some_and(|next| self.active.frame - next.frame >= self.fade_frames)
                && let Some(mut next) = self.incoming.take()
            {
                next.frame = self.active.frame;
                *self
                    .updates
                    .active_stream
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = next.stream.clone();
                self.active = next;
                self.updates
                    .quality
                    .store(self.active.quality, Ordering::Release);
            }
            self.updates
                .frame
                .store(self.active.frame, Ordering::Release);
        }
        sample
    }
}

impl Drop for AdaptiveSource {
    fn drop(&mut self) {
        self.updates.stop();
    }
}

impl Source for AdaptiveSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> u16 {
        self.updates.channels
    }
    fn sample_rate(&self) -> u32 {
        self.updates.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        self.updates.duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.active.audio.try_seek(pos)?;
        self.active.buffer.clear();
        self.channel = 0;
        self.active.frame = (pos.as_secs_f64() * self.sample_rate() as f64) as u64;
        self.updates
            .frame
            .store(self.active.frame, Ordering::Release);
        self.incoming = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::buffer::SamplesBuffer;

    #[test]
    fn detects_mp3_fallback_on_lossless_requests() {
        let duration = Some(Duration::from_secs(100));
        assert_eq!(
            audio_quality(b"ID3\x04\0\0\0\0\0\0\xff\xfb", Some(1_600_000), duration, 2),
            0
        );
        assert_eq!(
            audio_quality(&[0xff, 0xfb], Some(4_000_000), duration, 2),
            1
        );
        assert_eq!(audio_quality(b"fLaC", None, None, 1), 2);
    }

    fn ramp(rate: u32, quality: usize, offset: f32) -> Candidate {
        let samples = (0..rate * 4)
            .flat_map(|i| [offset + i as f32 / rate as f32 / 10.0; 2])
            .collect::<Vec<_>>();
        let mut candidate = Candidate {
            source: Box::new(SamplesBuffer::new(2, rate, samples)),
            first: VecDeque::new(),
            stream: None,
            quality,
        };
        candidate.validate().unwrap();
        candidate
    }

    #[test]
    fn upgrades_on_the_same_frame_across_sample_rates_without_downgrading() {
        let mut audio = AdaptiveSource::new(ramp(8000, 0, 0.0)).unwrap();
        let updates = audio.updates();
        assert_eq!(audio.by_ref().take(16000).count(), 16000);
        updates.offer(ramp(16000, 2, 0.5));
        updates.offer(ramp(8000, 1, 0.25));
        let mut previous = 0.1;
        for frame in 8000..8800 {
            let left = audio.next().unwrap();
            assert_eq!(Some(left), audio.next());
            assert!((left - previous).abs() < 0.003);
            if frame >= 8500 {
                assert!((left - (0.5 + frame as f32 / 80000.0)).abs() < 0.0001);
            }
            previous = left;
        }
        assert_eq!(updates.quality(), 2);
        assert!(!updates.wants(1));
        assert_eq!(audio.count(), (32000 - 8800) * 2);
    }

    #[test]
    fn seek_discards_misaligned_upgrade_and_stop_rejects_late_results() {
        let mut audio = AdaptiveSource::new(ramp(8000, 0, 0.0)).unwrap();
        let updates = audio.updates();
        updates.offer(ramp(8000, 1, 0.5));
        audio.try_seek(Duration::from_secs(2)).unwrap();
        assert!((audio.next().unwrap() - 0.2).abs() < 0.0001);
        assert_eq!(updates.quality(), 0);
        drop(audio);
        assert!(!updates.wants(2));
    }

    #[test]
    fn rejects_empty_and_incompatible_replacements() {
        let mut audio = AdaptiveSource::new(ramp(8000, 0, 0.0)).unwrap();
        let updates = audio.updates();
        assert!(Candidate::memory(vec![], 1).is_err());
        let mut short = ramp(8000, 2, 0.5);
        short.source = Box::new(SamplesBuffer::new(2, 8000, vec![0.5; 16000]));
        updates.offer(short);
        assert_eq!(audio.by_ref().take(16000).count(), 16000);
        assert_eq!(updates.quality(), 0);
    }
}
