//! 跟随系统默认输出设备。切换时只重建输出流，保留解码器和 Sink。
use rodio::cpal::{self, traits::HostTrait};
use rodio::queue::SourcesQueueOutput;
use rodio::{Device, DeviceTrait, OutputStream, OutputStreamBuilder, Source};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CHECK_INTERVAL: Duration = Duration::from_millis(500);

struct Endpoint {
    device: Device,
    stream: OutputStream,
    failed: Arc<AtomicBool>,
}

impl Endpoint {
    fn open(device: Device) -> Result<Self, String> {
        let failed = Arc::new(AtomicBool::new(false));
        let signal = failed.clone();
        let config = device
            .default_output_config()
            .map_err(|error| format!("无法读取系统音频配置: {error}"))?;
        // 预读能吸收解码抖动，设备缓冲则覆盖输出线程被系统短暂抢占的情况。
        let frames = config.sample_rate().0 / 20;
        let mut stream = OutputStreamBuilder::default()
            .with_device(device.clone())
            .with_supported_config(&config)
            .with_buffer_size(cpal::BufferSize::Fixed(frames))
            .with_error_callback(move |_| signal.store(true, Ordering::Release))
            .open_stream_or_fallback()
            .map_err(|error| format!("无法打开系统音频设备: {error}"))?;
        stream.log_on_drop(false);
        Ok(Self {
            device,
            stream,
            failed,
        })
    }
}

#[cfg(windows)]
fn same_device(left: &Device, right: &Device) -> bool {
    // WASAPI 的 PartialEq 比较端点 ID，能区分同名耳机。
    use cpal::platform::DeviceInner::Wasapi;
    matches!((left.as_inner(), right.as_inner()), (Wasapi(a), Wasapi(b)) if a == b)
}

#[cfg(not(windows))]
fn same_device(left: &Device, right: &Device) -> bool {
    left.name().ok() == right.name().ok()
}

pub(super) struct Output {
    endpoint: Endpoint,
    next_check: Instant,
    queue: Option<QueueSlot>,
}

impl Output {
    pub(super) fn new() -> Result<Self, String> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or("未找到默认音频设备")?;
        Ok(Self {
            endpoint: Endpoint::open(device)?,
            next_check: Instant::now() + CHECK_INTERVAL,
            queue: None,
        })
    }

    pub(super) fn connect(&mut self, queue: SourcesQueueOutput) {
        self.queue = Some(Arc::new(Mutex::new(Some(queue))));
        self.next_check = Instant::now();
        self.refresh();
    }

    pub(super) fn disconnect(&mut self) {
        self.queue = None;
    }

    pub(super) fn ready(&self) -> bool {
        !self.endpoint.failed.load(Ordering::Acquire)
            && self
                .queue
                .as_ref()
                .is_some_and(|slot| slot.lock().unwrap().is_none())
    }

    pub(super) fn refresh(&mut self) {
        if Instant::now() >= self.next_check {
            self.next_check = Instant::now() + CHECK_INTERVAL;
            match cpal::default_host().default_output_device() {
                None => self.endpoint.failed.store(true, Ordering::Release),
                Some(device) => {
                    if (self.endpoint.failed.load(Ordering::Acquire)
                        || !same_device(&self.endpoint.device, &device))
                        && let Ok(next) = Endpoint::open(device)
                    {
                        // 旧流释放时交还队列。异步释放时下次轮询再接管。
                        self.endpoint = next;
                    }
                }
            }
        }
        if let Some(slot) = &self.queue
            && !self.endpoint.failed.load(Ordering::Acquire)
            && let Some(source) = RoutedQueue::take(slot)
        {
            self.endpoint.stream.mixer().add(source);
        }
    }
}

// 仅交接时加锁，音频回调逐样本读取时独占队列。
type QueueSlot = Arc<Mutex<Option<SourcesQueueOutput>>>;

struct RoutedQueue {
    queue: Option<SourcesQueueOutput>,
    slot: QueueSlot,
}

impl RoutedQueue {
    fn take(slot: &QueueSlot) -> Option<Self> {
        let queue = slot.lock().unwrap().take()?;
        Some(Self {
            queue: Some(queue),
            slot: slot.clone(),
        })
    }
}

impl Drop for RoutedQueue {
    fn drop(&mut self) {
        *self.slot.lock().unwrap() = self.queue.take();
    }
}

impl Iterator for RoutedQueue {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        self.queue.as_mut().unwrap().next()
    }
}

impl Source for RoutedQueue {
    fn current_span_len(&self) -> Option<usize> {
        self.queue.as_ref().unwrap().current_span_len()
    }

    fn channels(&self) -> u16 {
        self.queue.as_ref().unwrap().channels()
    }

    fn sample_rate(&self) -> u32 {
        self.queue.as_ref().unwrap().sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rodio::{Sink, buffer::SamplesBuffer};

    #[test]
    fn queue_handoff_has_one_reader_and_preserves_samples() {
        let (sink, queue) = Sink::new();
        sink.append(SamplesBuffer::new(1, 48000, vec![0.25, 0.5, 0.75]));
        let slot = Arc::new(Mutex::new(Some(queue)));
        let mut first = RoutedQueue::take(&slot).unwrap();
        assert!(RoutedQueue::take(&slot).is_none());
        assert_eq!(first.next(), Some(0.25));
        drop(first);
        let mut second = RoutedQueue::take(&slot).unwrap();
        assert_eq!(second.next(), Some(0.5));
        assert_eq!(second.next(), Some(0.75));
    }

    #[test]
    #[ignore = "需要系统默认音频输出设备"]
    fn reopen_failed_endpoint_during_playback_and_pause() {
        let mut output = Output::new().unwrap();
        let (sink, queue) = Sink::new();
        sink.set_volume(0.3);
        sink.append(SamplesBuffer::new(2, 48000, vec![0.0; 48000 * 20]));
        output.connect(queue);
        let wait_for_progress = |position| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while sink.get_pos() <= position {
                assert!(Instant::now() < deadline, "音频输出未推进");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait_for_progress(Duration::from_millis(100));
        let playing = sink.get_pos();
        let mut reopen = || {
            let old = output.endpoint.failed.clone();
            old.store(true, Ordering::Release);
            output.next_check = Instant::now();
            output.refresh();
            assert!(!Arc::ptr_eq(&old, &output.endpoint.failed));
        };
        reopen();
        wait_for_progress(playing);
        sink.pause();
        std::thread::sleep(Duration::from_millis(100));
        let paused = sink.get_pos();
        reopen();
        assert!(sink.is_paused());
        assert_eq!(sink.volume(), 0.3);
        assert_eq!(sink.get_pos(), paused);
        sink.play();
        wait_for_progress(paused);
    }
}
