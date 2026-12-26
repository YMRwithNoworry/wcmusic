//! 在独立线程上解码并处理音效。Sink 在预读之后控制音量、暂停和进度。
use rodio::{Source, source::SeekError};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::Duration;

// 8 个约 20ms 的块在两端循环使用，48kHz 立体声约占 60 KiB。
const BLOCKS: usize = 8;

enum Request {
    Fill(Vec<f32>),
    Seek(Duration, SyncSender<Result<(), SeekError>>),
}

pub(super) struct Prefetch {
    requests: SyncSender<Request>,
    ready: Receiver<Vec<f32>>,
    block: Vec<f32>,
    block_size: usize,
    index: usize,
    channels: u16,
    rate: u32,
    duration: Option<Duration>,
    silence_us: Arc<AtomicU64>,
    silent_samples: u64,
    padding: usize,
}

impl Prefetch {
    pub(super) fn new(
        mut source: impl Source + Send + 'static,
        silence_us: Arc<AtomicU64>,
    ) -> Self {
        let channels = source.channels();
        let rate = source.sample_rate();
        let duration = source.total_duration();
        let samples = (rate / 50).max(1) as usize * channels as usize;
        let (requests, work) = sync_channel(BLOCKS + 1);
        let (filled, ready) = sync_channel(BLOCKS);
        for _ in 0..BLOCKS {
            requests
                .send(Request::Fill(Vec::with_capacity(samples)))
                .unwrap();
        }
        std::thread::spawn(move || {
            while let Ok(request) = work.recv() {
                match request {
                    Request::Fill(mut block) => {
                        block.clear();
                        block.extend(source.by_ref().take(samples));
                        if filled.send(block).is_err() {
                            break;
                        }
                    }
                    Request::Seek(position, reply) => {
                        let _ = reply.send(source.try_seek(position));
                    }
                }
            }
        });
        // 首块在播放控制线程等待，避免刚启动时声卡先读到空队列。
        let block = ready.recv().unwrap_or_default();
        Self {
            requests,
            ready,
            block,
            block_size: samples,
            index: 0,
            channels,
            rate,
            duration,
            silence_us,
            silent_samples: 0,
            padding: 0,
        }
    }

    fn refill(&mut self) -> Option<()> {
        match self.ready.try_recv() {
            Ok(next) => {
                let used = std::mem::replace(&mut self.block, next);
                self.index = 0;
                let _ = self.requests.try_send(Request::Fill(used));
                Some(())
            }
            Err(TryRecvError::Disconnected) => None,
            Err(TryRecvError::Empty) => {
                // 临时缺数据时按完整声道帧补静音，避免左右声道错位和歌词超前。
                self.padding = (self.rate / 1000).max(1) as usize * self.channels as usize;
                self.silent_samples += self.padding as u64;
                let per_second = self.rate as u64 * self.channels as u64;
                self.silence_us.store(
                    self.silent_samples * 1_000_000 / per_second,
                    Ordering::Relaxed,
                );
                Some(())
            }
        }
    }
}

impl Iterator for Prefetch {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.index == self.block.len() && self.padding == 0 {
            if self.block.len() < self.block_size {
                return None;
            }
            self.refill()?;
        }
        if self.padding > 0 {
            self.padding -= 1;
            return Some(0.0);
        }
        let sample = *self.block.get(self.index)?;
        self.index += 1;
        Some(sample)
    }
}

impl Source for Prefetch {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.duration
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        // FIFO 确保收到确认时所有旧块都已返回，失败则保留原预读数据。
        let (reply, result) = sync_channel(1);
        let send = |request| {
            self.requests
                .send(request)
                .map_err(|error| SeekError::Other(Box::new(error)))
        };
        let receive = || {
            self.ready
                .recv()
                .map_err(|error| SeekError::Other(Box::new(error)))
        };
        send(Request::Seek(position, reply))?;
        result
            .recv()
            .map_err(|error| SeekError::Other(Box::new(error)))??;
        let phase = self.index % self.channels as usize;
        for _ in 1..BLOCKS {
            send(Request::Fill(receive()?))?;
        }
        let old = std::mem::replace(&mut self.block, receive()?);
        send(Request::Fill(old))?;
        self.index = phase.min(self.block.len());
        self.padding = 0;
        self.silent_samples = 0;
        self.silence_us.store(0, Ordering::Relaxed);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SpatialSource;
    use rodio::buffer::SamplesBuffer;
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    #[test]
    #[ignore = "需要本机音频设备和 release 构建"]
    fn spatial_output_covers_decoder_stall_on_default_device() {
        let mut player = crate::audio::AudioPlayer::new().unwrap();
        player.set_spatial_audio_enabled(true);
        player.set_volume(0.0);
        let (done, stalled) = sync_channel(1);
        let mut blocks = 0;
        let source = SamplesBuffer::new(2, 48000, vec![0.1; 96000]).periodic_access(
            Duration::from_millis(20),
            move |_| {
                blocks += 1;
                if blocks == 16 {
                    std::thread::sleep(Duration::from_millis(75));
                    done.send(()).unwrap();
                }
            },
        );
        player.start_source(source);
        stalled.recv_timeout(Duration::from_secs(3)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while player.position().unwrap() < Duration::from_millis(750) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(player.silence_us.load(Ordering::Relaxed), 0);
        player.stop();
    }

    #[test]
    fn seek_discards_prefetched_samples_and_preserves_channels_and_eof() {
        let input = SamplesBuffer::new(2, 1000, (0..2000).map(|i| i as f32).collect::<Vec<_>>());
        let mut audio = Prefetch::new(input, Arc::default());
        assert_eq!(audio.next(), Some(0.0));
        audio.try_seek(Duration::from_millis(500)).unwrap();
        assert_eq!(audio.next(), Some(1001.0));
        audio.try_seek(Duration::from_millis(999)).unwrap();
        assert_eq!(audio.next(), Some(1998.0));
        assert_eq!(audio.next(), Some(1999.0));
        assert_eq!(audio.next(), None);
    }

    #[test]
    fn spatial_playback_survives_stalled_decoder() {
        let samples: Vec<_> = (0..48000).map(|i| (i as f32 * 0.05).sin() * 0.25).collect();
        let spatial = |data| {
            SpatialSource::new(
                SamplesBuffer::new(2, 48000, data),
                Arc::new(AtomicBool::new(true)),
            )
        };
        let count = 48000 * 2 * 120 / 1000;
        let mut reference = spatial(samples.clone());
        let start = Instant::now();
        let expected: Vec<_> = reference.by_ref().take(count).collect();
        let direct = start.elapsed();

        // 到第八块时挂起生产者，验证声卡仍可完整读出 120ms 的已处理音频。
        let (stall, stalled) = sync_channel(1);
        let (resume, wait) = sync_channel(1);
        let mut blocks = 0;
        let source = spatial(samples).periodic_access(Duration::from_millis(20), move |_| {
            blocks += 1;
            if blocks == BLOCKS {
                stall.send(()).unwrap();
                let _ = wait.recv();
            }
        });
        let silence = Arc::default();
        let mut audio = Prefetch::new(source, Arc::clone(&silence));
        stalled.recv_timeout(Duration::from_secs(5)).unwrap();
        let start = Instant::now();
        let actual: Vec<_> = audio.by_ref().take(count).collect();
        let buffered = start.elapsed();
        assert_eq!(actual, expected);
        assert_eq!(silence.load(Ordering::Relaxed), 0);
        eprintln!("120ms spatial audio: direct {direct:?}, prefetched {buffered:?}");
        audio.by_ref().take(48000 * 2 * 30 / 1000).for_each(drop);
        assert!(silence.load(Ordering::Relaxed) > 0);
        resume.send(()).unwrap();
        audio.try_seek(Duration::ZERO).unwrap();
        assert_eq!(silence.load(Ordering::Relaxed), 0);
    }
}
