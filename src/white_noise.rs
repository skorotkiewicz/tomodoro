use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use cpal::Error;

use crate::audio_output::AudioOutput;

/// One output stream; dropping it stops playback and releases the device.
pub(crate) struct WhiteNoise {
    volume: Arc<AtomicU8>,
    output: AudioOutput,
}

impl WhiteNoise {
    pub(crate) fn start(volume: u8) -> Result<Self, Error> {
        let volume = Arc::new(AtomicU8::new(volume));
        let control = Arc::clone(&volume);
        let output = AudioOutput::start(move |sample_rate| {
            let mut noise = NoiseSamples::new(sample_rate);
            move || noise.next_sample(control.load(Ordering::Relaxed))
        })?;
        Ok(Self { volume, output })
    }

    pub(crate) fn set_volume(&self, volume: u8) {
        self.volume.store(volume, Ordering::Relaxed);
    }

    pub(crate) fn has_failed(&self) -> bool {
        self.output.has_failed()
    }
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
