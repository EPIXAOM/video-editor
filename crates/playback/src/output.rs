//! การ์ดเสียงและนาฬิกาที่นับจากเสียงที่ออกจริง

use crate::PlaybackError;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, Stream, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};
use ve_media::timeline_audio::CHANNELS;

/// `samples` ชุดหนึ่งเริ่มดังที่เวลา `at`
struct Anchor {
    at: Instant,
    first: i64,
    count: i64,
}

#[derive(Default)]
struct Shared {
    lost: AtomicBool,
    /// ป้อนเสียงครบแล้ว ความเงียบหลังจากนี้ไม่ใช่เสียงขาด
    finished: AtomicBool,
    gaps: AtomicU64,
}

pub struct Output {
    stream: Stream,
    anchors: Consumer<Anchor>,
    latest: Option<Anchor>,
    shared: Arc<Shared>,
    sample_rate: u32,
}

/// ปลายทางที่ thread ถอดรหัสเสียงป้อนข้อมูลเข้า
pub struct Feed {
    pub samples: Producer<f32>,
    shared: Arc<Shared>,
}

impl Feed {
    pub fn finish(&self) {
        self.shared.finished.store(true, Ordering::Release);
    }
}

fn device_error(e: impl std::fmt::Display) -> PlaybackError {
    PlaybackError::Device(e.to_string())
}

impl Output {
    /// เปิดการ์ดเสียงแต่ยังไม่เริ่มเล่น
    ///
    /// `extra_delay` คือเวลาที่เสียงช้ากว่าที่ Windows รายงาน ไดรเวอร์ที่มีตัวปรับแต่งเสียง
    /// อาจช้าได้ราว 0.1 วินาทีโดยไม่บอก
    pub fn open(buffer_seconds: f64, extra_delay: Duration) -> Result<(Self, Feed), PlaybackError> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| PlaybackError::Device("no output device".into()))?;
        // cpal เปิดลำโพงเริ่มต้นบน thread กลางของ Windows ซึ่งบางครั้งใช้ไม่ได้อีกจนกว่าจะปิดโปรแกรม
        // (RPC_E_CHANGED_MODE) การระบุอุปกรณ์เดียวกันโดยตรงไม่ผ่าน thread นั้น
        let first = Self::open_device(&device, buffer_seconds, extra_delay);
        let Err(problem) = first else { return first };
        let same = |d: &cpal::Device| matches!((d.id(), device.id()), (Ok(a), Ok(b)) if a == b);
        let named = host.output_devices().ok().and_then(|mut d| d.find(same));
        let Some(named) = named else {
            return Err(problem);
        };
        tracing::info!("opening the output device directly: {problem}");
        Self::open_device(&named, buffer_seconds, extra_delay)
    }

    fn open_device(
        device: &cpal::Device,
        buffer_seconds: f64,
        extra_delay: Duration,
    ) -> Result<(Self, Feed), PlaybackError> {
        let supported = device.default_output_config().map_err(device_error)?;
        let config: StreamConfig = supported.config();
        let sample_rate = config.sample_rate;
        let device_channels = usize::from(config.channels);

        let capacity = (buffer_seconds * f64::from(sample_rate)) as usize * CHANNELS;
        let (producer, mut samples) = RingBuffer::<f32>::new(capacity);
        let (mut anchor_out, anchors) = RingBuffer::new(256);
        let shared = Arc::new(Shared::default());
        let state = shared.clone();
        let mut played = 0;
        // ห้ามจองหน่วยความจำ ล็อก หรืออ่านไฟล์ใน callback นี้
        let callback = move |data: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let finished = state.finished.load(Ordering::Acquire);
            let wanted = data.len() / device_channels;
            let count = wanted.min(samples.slots() / CHANNELS);
            for (index, frame) in data.chunks_exact_mut(device_channels).enumerate() {
                frame.fill(0.0);
                if index >= count {
                    continue;
                }
                let left = samples.pop().unwrap_or(0.0);
                let right = samples.pop().unwrap_or(0.0);
                match frame {
                    [mono] => *mono = f32::midpoint(left, right),
                    [l, r, ..] => (*l, *r) = (left, right),
                    [] => {}
                }
            }
            if count < wanted && !finished {
                state.gaps.fetch_add(1, Ordering::Relaxed);
            }
            if count > 0 {
                let time = info.timestamp();
                let delay = time.playback.checked_duration_since(time.callback);
                let count = count as i64;
                // ถ้าเต็มแปลว่าไม่มีใครอ่านเวลาอยู่ ข้ามไปได้
                let _ = anchor_out.push(Anchor {
                    at: Instant::now() + delay.unwrap_or_default() + extra_delay,
                    first: played,
                    count,
                });
                played += count;
            }
        };
        let state = shared.clone();
        let on_error = move |e: cpal::Error| {
            tracing::warn!("audio device: {e}");
            if matches!(
                e.kind(),
                ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
            ) {
                state.lost.store(true, Ordering::Release);
            }
        };
        let timeout = Some(Duration::from_secs(3));
        let stream = device
            .build_output_stream(config, callback, on_error, timeout)
            .map_err(device_error)?;
        let output = Self {
            stream,
            anchors,
            latest: None,
            shared: shared.clone(),
            sample_rate,
        };
        let samples = producer;
        Ok((output, Feed { samples, shared }))
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn start(&self) -> Result<(), PlaybackError> {
        self.stream.play().map_err(device_error)
    }

    pub fn is_lost(&self) -> bool {
        self.shared.lost.load(Ordering::Acquire)
    }

    pub fn gaps(&self) -> u64 {
        self.shared.gaps.load(Ordering::Relaxed)
    }

    /// จำนวน sample ที่ดังไปแล้ว None ถ้ายังไม่เริ่มดัง ถ้าเสียงขาดเวลาจะหยุดรอ
    pub fn played(&mut self) -> Option<i64> {
        while let Ok(anchor) = self.anchors.pop() {
            self.latest = Some(anchor);
        }
        let anchor = self.latest.as_ref()?;
        let now = Instant::now();
        let offset = match now.checked_duration_since(anchor.at) {
            Some(after) => after.as_secs_f64(),
            None => -(anchor.at - now).as_secs_f64(),
        };
        let offset = (offset * f64::from(self.sample_rate)) as i64;
        let position = anchor.first + offset.min(anchor.count);
        (position >= 0).then_some(position)
    }
}
