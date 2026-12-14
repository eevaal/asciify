//! Explicit live sources with one pending frame and three bounded pixel leases.

mod native;

use std::{
    fmt,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use asciify_core::{Frame, FrameView, MAX_FRAME_EDGE, MAX_FRAME_PIXELS, PixelFormat};

/// A request to start a new source. Native choices open a picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A single display or window selected in the desktop picker.
    Screen,
    /// A video-only capture device selected by the user.
    Camera,
    /// Paced, moving 1080p reference pattern. No device permissions.
    Pattern,
    /// The same deterministic pattern paced at 60 FPS for qualification.
    Pattern60,
}

/// Producer failures. No device identifiers, titles or paths cross this boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureError {
    /// No compatible adapter or required runtime.
    Unsupported,
    /// User dismissed the source picker.
    Cancelled,
    /// Access was refused or revoked.
    Denied,
    /// No device or the selected source disappeared.
    Unavailable,
    /// Unsupported frame layout or dimensions.
    Format,
    /// Failed to start or communicate with the capture worker.
    Worker,
    /// The adapter did not acknowledge cancellation in time.
    Timeout,
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "Capture unavailable. Check desktop and capture prerequisites.",
            Self::Cancelled => "Source selection cancelled.",
            Self::Denied => "Access denied or revoked. Check privacy settings and try again.",
            Self::Unavailable => "Source unavailable. Reconnect it or select a different source.",
            Self::Format => "Unsupported frame size or format. Try a smaller source.",
            Self::Worker => "Capture worker failed. Restart capture.",
            Self::Timeout => "Capture did not stop in time. The helper was terminated.",
        })
    }
}
impl std::error::Error for CaptureError {}

type Result<T> = std::result::Result<T, CaptureError>;

/// Monotonic delivery metadata. Native source clock timestamps are unavailable.
#[derive(Clone, Copy, Debug)]
pub struct FrameMeta {
    /// Caller-assigned session generation.
    pub generation: u64,
    /// One-based sample number, including replaced frames.
    pub sequence: u64,
    /// Time at first receipt by the Rust adapter.
    pub received: Instant,
}

/// Immutable pixels. Dropping the last reference returns storage to the session.
#[derive(Debug)]
pub struct Sample {
    /// Time and identity of this sample.
    pub meta: FrameMeta,
    pixels: Option<Frame>,
    recycle: mpsc::SyncSender<Vec<u8>>,
}

impl Sample {
    /// Validated packed BGRA pixels, with dimensions and format.
    pub fn view(&self) -> FrameView<'_> {
        self.pixels.as_ref().expect("leased until drop").view()
    }
}

impl Drop for Sample {
    fn drop(&mut self) {
        if let Some(frame) = self.pixels.take() {
            let _ = self.recycle.try_send(frame.into_bytes());
        }
    }
}

/// Cumulative adapter statistics, independent of rendering.
#[derive(Default, Clone, Copy, Debug)]
pub struct Counts {
    /// Complete frames read, including discarded samples.
    pub received: u64,
    /// Pending samples replaced before consumption.
    pub replaced: u64,
    /// Frames discarded while all leases were in use.
    pub saturated: u64,
}

#[derive(Default)]
struct Slot {
    pending: Option<Arc<Sample>>,
    counts: Counts,
    stopped: bool,
}

struct Producer {
    generation: u64,
    slot: Arc<Mutex<Slot>>,
    recycle: mpsc::SyncSender<Vec<u8>>,
    free: mpsc::Receiver<Vec<u8>>,
}

impl Producer {
    fn new(generation: u64, slot: Arc<Mutex<Slot>>) -> Self {
        let (recycle, free) = mpsc::sync_channel(3);
        for _ in 0..3 {
            recycle.try_send(Vec::new()).unwrap();
        }
        Self {
            generation,
            slot,
            recycle,
            free,
        }
    }

    fn stopped(&self) -> bool {
        self.slot.lock().unwrap().stopped
    }

    fn acquire(&self, width: u32, height: u32) -> Result<Option<Vec<u8>>> {
        let area = u64::from(width) * u64::from(height);
        if area == 0 || area > MAX_FRAME_PIXELS || width.max(height) > MAX_FRAME_EDGE {
            return Err(CaptureError::Format);
        }
        let Ok(mut bytes) = self.free.try_recv() else {
            let mut slot = self.slot.lock().unwrap();
            slot.counts.received += 1;
            slot.counts.saturated += 1;
            return Ok(None);
        };
        let len = area as usize * 4;
        if bytes.capacity() < len {
            bytes = Vec::new();
            bytes
                .try_reserve_exact(len)
                .map_err(|_| CaptureError::Worker)?;
        }
        bytes.resize(len, 0);
        Ok(Some(bytes))
    }

    fn publish(&self, bytes: Vec<u8>, width: u32, height: u32, received: Instant) -> Result<()> {
        let frame = Frame::new(bytes, width, height, width as usize * 4, PixelFormat::Bgra8)
            .map_err(|_| CaptureError::Format)?;
        let mut slot = self.slot.lock().unwrap();
        if slot.stopped {
            return Ok(());
        }
        slot.counts.received += 1;
        let sample = Sample {
            meta: FrameMeta {
                generation: self.generation,
                sequence: slot.counts.received,
                received,
            },
            pixels: Some(frame),
            recycle: self.recycle.clone(),
        };
        if slot.pending.replace(Arc::new(sample)).is_some() {
            slot.counts.replaced += 1;
        }
        Ok(())
    }

    fn pattern(&self, fps: u64) -> Result<()> {
        let period = Duration::from_nanos(1_000_000_000 / fps);
        let mut next = Instant::now();
        let mut phase = 17_u8;
        while !self.stopped() {
            if let Some(mut bytes) = self.acquire(1920, 1080)? {
                for (y, row) in bytes
                    .as_chunks_mut::<{ 1920 * 4 }>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let wave = (x as u8).wrapping_add(phase);
                        *pixel = [wave, y as u8, wave ^ y as u8, 255];
                    }
                }
                self.publish(bytes, 1920, 1080, Instant::now())?;
            }
            phase = phase.wrapping_add(3);
            next += period;
            if next < Instant::now() {
                next = Instant::now();
            }
            thread::park_timeout(next.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }
}

/// The session owns one worker. Stop before switching and wait for completion off the UI thread.
pub struct CaptureSession {
    slot: Arc<Mutex<Slot>>,
    worker: Option<JoinHandle<Result<()>>>,
}

impl CaptureSession {
    /// Begin an explicit selection. Permission and startup errors arrive through finish.
    pub fn start(source: Source, generation: u64) -> Result<Self> {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let producer = Producer::new(generation, slot.clone());
        let worker = thread::Builder::new()
            .name("capture".into())
            .spawn(move || match source {
                Source::Pattern => producer.pattern(30),
                Source::Pattern60 => producer.pattern(60),
                _ => native::run(source, producer),
            })
            .map_err(|_| CaptureError::Worker)?;
        Ok(Self {
            slot,
            worker: Some(worker),
        })
    }

    /// Remove the newest pending sample without waiting.
    pub fn take(&self) -> Option<Arc<Sample>> {
        self.slot.lock().unwrap().pending.take()
    }

    /// Snapshot counters even if no frame is available.
    pub fn counts(&self) -> Counts {
        self.slot.lock().unwrap().counts
    }

    /// Invalidate the pending sample and signal cancellation. Safe to repeat.
    pub fn stop(&self) {
        let mut slot = self.slot.lock().unwrap();
        slot.stopped = true;
        slot.pending = None;
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }

    /// Whether the producer has completed teardown, including helper exit.
    pub fn finished(&self) -> bool {
        self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Cancel and join the worker. Call on a background thread.
    pub fn finish(mut self) -> Result<()> {
        self.stop();
        self.worker
            .take()
            .unwrap()
            .join()
            .map_err(|_| CaptureError::Worker)?
    }
}

impl Drop for CaptureSession {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_consumer_only_gets_newest_and_leases_are_bounded() {
        let slot = Arc::new(Mutex::new(Slot::default()));
        let p = Producer::new(42, slot.clone());
        let send = || {
            if let Some(mut bytes) = p.acquire(1, 1).unwrap() {
                bytes.copy_from_slice(&[3, 2, 1, 255]);
                p.publish(bytes, 1, 1, Instant::now()).unwrap();
            }
        };
        for _ in 0..1000 {
            send();
        }
        let take = || slot.lock().unwrap().pending.take().unwrap();
        let first = take();
        assert_eq!(first.meta.sequence, 1000);
        assert_eq!(first.meta.generation, 42);
        assert_eq!(first.view().row(0).unwrap(), &[3, 2, 1, 255]);
        assert_eq!(slot.lock().unwrap().counts.replaced, 999);
        send();
        let second = take();
        send();
        let third = take();
        send();
        assert_eq!(slot.lock().unwrap().counts.saturated, 1);
        drop((first, second, third));
        send();
        assert_eq!(take().meta.sequence, 1004);
        assert_eq!(p.acquire(u32::MAX, 2), Err(CaptureError::Format));
    }

    #[test]
    fn cancellation_discards_late_publications_and_allows_restart() {
        for generation in 1..=2 {
            let session = CaptureSession::start(Source::Pattern, generation).unwrap();
            let start = Instant::now();
            let sample = loop {
                if let Some(frame) = session.take() {
                    break frame;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(sample.meta.generation, generation);
            assert_eq!(sample.view().width(), 1920);
            session.stop();
            session.stop();
            assert!(session.take().is_none());
            session.finish().unwrap();
        }
    }
}
