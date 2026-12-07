use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use cpal::{
    Device, Error, ErrorKind, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
    traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _},
};

/// A playing default-device stream that duplicates mono samples across output channels.
pub(crate) struct AudioOutput {
    // The device callback signals failure without blocking it or the UI.
    failed: Arc<AtomicBool>,
    _stream: Stream,
}

impl AudioOutput {
    pub(crate) fn start<S>(samples: impl FnOnce(u32) -> S) -> Result<Self, Error>
    where
        S: FnMut() -> f32 + Send + 'static,
    {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(ErrorKind::DeviceNotAvailable)?;
        let supported = device.default_output_config()?;
        let config = supported.config();
        let samples = samples(config.sample_rate);
        let failed = Arc::new(AtomicBool::new(false));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, config, samples, &failed),
            SampleFormat::F64 => build::<f64>(&device, config, samples, &failed),
            SampleFormat::I16 => build::<i16>(&device, config, samples, &failed),
            SampleFormat::I24 => build::<cpal::I24>(&device, config, samples, &failed),
            SampleFormat::I32 => build::<i32>(&device, config, samples, &failed),
            SampleFormat::U16 => build::<u16>(&device, config, samples, &failed),
            _ => Err(ErrorKind::UnsupportedConfig.into()),
        }?;
        stream.play()?;
        Ok(Self {
            failed,
            _stream: stream,
        })
    }

    pub(crate) fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
}

fn build<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: StreamConfig,
    mut samples: impl FnMut() -> f32 + Send + 'static,
    failed: &Arc<AtomicBool>,
) -> Result<Stream, Error> {
    let channels = usize::from(config.channels);
    let failed = Arc::clone(failed);
    device.build_output_stream(
        config,
        move |output: &mut [T], _| {
            for frame in output.chunks_mut(channels) {
                frame.fill(T::from_sample(samples()));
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
