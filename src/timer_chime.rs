use std::{f32::consts::TAU, time::Duration};

use gpui_kit::{App, AppContext as _};

use crate::audio_output::AudioOutput;

const NOTE_LENGTH: f32 = 0.20;
const SECOND_NOTE_START: f32 = 0.24;

/// Plays a short two-note cue independently of the notification and focus-noise stream.
pub(crate) fn play(cx: &App) {
    let executor = cx.background_executor().clone();
    cx.background_spawn(async move {
        let output = AudioOutput::start(|sample_rate| {
            let mut frame = 0;
            move || {
                let sample = sample_at(frame as f32 / sample_rate as f32);
                frame += 1;
                sample
            }
        });
        match output {
            Ok(output) => {
                // The tone is under half a second. Leave time for the device to drain its buffer.
                executor.timer(Duration::from_secs(1)).await;
                if output.has_failed() {
                    eprintln!("The timer sound's audio output failed");
                }
            }
            Err(error) => eprintln!("Couldn't play the timer sound: {error}"),
        }
    })
    .detach();
}

fn sample_at(time: f32) -> f32 {
    let (elapsed, frequency) = if time < SECOND_NOTE_START {
        (time, 660.)
    } else {
        (time - SECOND_NOTE_START, 880.)
    };
    if elapsed >= NOTE_LENGTH {
        return 0.;
    }
    let attack = (elapsed / 0.012).min(1.);
    let release = (1. - elapsed / NOTE_LENGTH).powi(2);
    let angle = TAU * frequency * elapsed;
    0.34 * attack * release * (angle.sin() + 0.12 * (2. * angle).sin())
}

#[cfg(test)]
mod tests {
    use super::sample_at;

    #[test]
    fn plays_two_bounded_notes_with_silence_between_and_after() {
        assert_eq!(sample_at(0.), 0.);
        assert_eq!(sample_at(0.22), 0.);
        assert_eq!(sample_at(0.45), 0.);
        for start in [0., 0.24] {
            let peak = (0..9_600)
                .map(|frame| sample_at(start + frame as f32 / 48_000.).abs())
                .fold(0., f32::max);
            assert!(
                peak > 0.15 && peak < 0.4,
                "Each note must play with headroom, got peak {peak}"
            );
        }
    }
}
