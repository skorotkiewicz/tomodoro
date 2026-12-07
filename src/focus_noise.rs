use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

use cpal::Error;

use crate::audio_output::AudioOutput;

/// One output stream; dropping it stops playback and releases the device.
pub(crate) struct FocusNoise {
    volume: Arc<AtomicU8>,
    output: AudioOutput,
}

impl FocusNoise {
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

// Cascading -6 dB high shelves spaced two octaves apart approximates pink noise:
// the spectrum slopes down by about 3 dB per octave before the extra treble roll-off.
const SHELF_CORNERS_HZ: [f32; 4] = [45., 180., 720., 2880.];

struct LowPass {
    level: f32,
    response: f32,
}

impl LowPass {
    fn new(sample_rate: f32, cutoff_hz: f32) -> Self {
        Self {
            level: 0.,
            response: 1. - (-std::f32::consts::TAU * cutoff_hz / sample_rate).exp(),
        }
    }

    fn filter(&mut self, sample: f32) -> f32 {
        self.level += self.response * (sample - self.level);
        self.level
    }
}

struct NoiseSamples {
    random: u64,
    pink_shelves: [LowPass; SHELF_CORNERS_HZ.len()],
    rumble: LowPass,
    treble: LowPass,
    makeup_gain: f32,
    gain: f32,
    smoothing: f32,
}

impl NoiseSamples {
    fn new(sample_rate: u32) -> Self {
        let rate = sample_rate as f32;
        Self {
            random: 0,
            pink_shelves: SHELF_CORNERS_HZ.map(|hz| LowPass::new(rate, hz)),
            rumble: LowPass::new(rate, 30.),
            treble: LowPass::new(rate, 5200.),
            // Compensate for the quieter filtered signal and changing sample rate.
            makeup_gain: 1.6 * (rate / 48_000.).sqrt(),
            gain: 0.,
            // Keep the existing smooth fade-in and volume changes.
            smoothing: 1. - (-50. / rate).exp(),
        }
    }

    fn next_sample(&mut self, volume: u8) -> f32 {
        let mut sample = self.next_white_sample();
        for shelf in &mut self.pink_shelves {
            sample = 0.5 * (sample + shelf.filter(sample));
        }
        let without_rumble = sample - self.rumble.filter(sample);
        let pink = self.treble.filter(without_rumble) * self.makeup_gain;

        let target = f32::from(volume.min(100)) / 100.;
        self.gain += (target - self.gain) * self.smoothing;
        // Leave headroom for the completion chime and exceptional noise peaks.
        pink.clamp(-0.5, 0.5) * self.gain
    }

    fn next_white_sample(&mut self) -> f32 {
        // SplitMix64 generates a fresh sample for each frame without allocating or looping a file.
        self.random = self.random.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let bits = (self.random ^ (self.random >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        let uniform = ((bits ^ (bits >> 31)) >> 40) as f32 / (1_u32 << 24) as f32;
        2. * uniform - 1.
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
            assert!(sample.abs() <= 0.5, "Playback should preserve headroom");
            positive |= sample > 0.01;
            negative |= sample < -0.01;
        }
        assert!(positive && negative, "Noise should oscillate around zero");
    }

    #[test]
    fn pink_noise_softens_rapid_changes_at_common_sample_rates() {
        for rate in [44_100, 48_000, 96_000] {
            let mut noise = NoiseSamples::new(rate);
            let mut white = NoiseSamples::new(rate);
            let pink_ratio = relative_difference_power((0..rate).map(|_| noise.next_sample(100)));
            let white_ratio =
                relative_difference_power((0..rate).map(|_| white.next_white_sample()));
            assert!(
                pink_ratio < white_ratio / 3.,
                "Pink noise should have much less treble than white noise at {rate} Hz"
            );
        }
    }

    fn relative_difference_power(samples: impl Iterator<Item = f32>) -> f32 {
        let mut previous = 0.;
        let mut signal_power = 0.;
        let mut difference_power = 0.;
        for sample in samples {
            signal_power += sample * sample;
            difference_power += (sample - previous).powi(2);
            previous = sample;
        }
        difference_power / signal_power
    }
}
