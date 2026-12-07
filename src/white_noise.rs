use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    time::Duration,
};

use cpal::{
    Device, Error, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _},
};

/// One output stream; dropping it stops playback and releases the device.
pub(crate) struct WhiteNoise {
    // The device callback and UI run independently. These two values need no lock.
    volume: Arc<AtomicU8>,
    failed: Arc<AtomicBool>,
    _stream: Stream,
}

impl WhiteNoise {
    pub(crate) fn start(volume: u8) -> Result<Self, Error> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let config = device.default_output_config()?;
        let volume = Arc::new(AtomicU8::new(volume));
        let failed = Arc::new(AtomicBool::new(false));
        let format = config.sample_format();
        let config = config.config();
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, &volume, &failed),
            SampleFormat::F64 => build::<f64>(&device, config, &volume, &failed),
            SampleFormat::I16 => build::<i16>(&device, config, &volume, &failed),
            SampleFormat::I24 => build::<cpal::I24>(&device, config, &volume, &failed),
            SampleFormat::I32 => build::<i32>(&device, config, &volume, &failed),
            SampleFormat::U16 => build::<u16>(&device, config, &volume, &failed),
            _ => Err(ErrorKind::UnsupportedConfig.into()),
        }?;
        stream.play()?;
        Ok(Self {
            volume,
            failed,
            _stream: stream,
        })
    }

    pub(crate) fn set_volume(&self, volume: u8) {
        self.volume.store(volume, Ordering::Relaxed);
    }

    pub(crate) fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    volume: &Arc<AtomicU8>,
    failed: &Arc<AtomicBool>,
) -> Result<Stream, Error> {
    let channels = usize::from(config.channels);
    let mut noise = NoiseSamples::new(config.sample_rate);
    let volume = Arc::clone(volume);
    let failed = Arc::clone(failed);
    device.build_output_stream(
        config,
        move |output: &mut [T], _| {
            let volume = volume.load(Ordering::Relaxed);
            for frame in output.chunks_mut(channels) {
                frame.fill(T::from_sample(noise.next_sample(volume)));
            }
        },
        move |error| {
            if !matches!(error.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                failed.store(true, Ordering::Relaxed);
            }
        },
        Some(Duration::from_secs(2)),
    )
}

struct NoiseSamples {
    random: u64,
    gain: f32,
    smoothing: f32,
}

impl NoiseSamples {
    fn new(sample_rate: u32) -> Self {
        // Smooth changes over tens of milliseconds to avoid clicks, including on start.
        Self {
            random: 0,
            gain: 0.,
            smoothing: 1. - (-50. / sample_rate as f32).exp(),
        }
    }

    fn next_sample(&mut self, volume: u8) -> f32 {
        // SplitMix64 generates a fresh sample for each frame without allocating or looping a file.
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let bits = (self.random ^ (self.random >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let uniform = ((bits ^ (bits >> 31)) >> 40) as f32 / (1_u32 << 24) as f32;
        // Leave headroom for steady broadband noise at maximum volume.
        let target = f32::from(volume.min(100)) * 0.0025;
        self.gain += (target - self.gain) * self.smoothing;
        (2. * uniform - 1.) * self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::NoiseSamples;

    #[test]
    fn starts_silent_and_produces_bounded_noise_of_both_signs() {
        let mut noise = NoiseSamples::new(48_000);
        assert_eq!(noise.next_sample(0), 0.);
        let mut positive = false;
        let mut negative = false;
        for _ in 0..48_000 {
            let sample = noise.next_sample(100);
            assert!(sample.abs() <= 0.25, "Playback should preserve headroom");
            positive |= sample > 0.01;
            negative |= sample < -0.01;
        }
        assert!(
            positive && negative,
            "White noise should oscillate around zero"
        );
    }
}
