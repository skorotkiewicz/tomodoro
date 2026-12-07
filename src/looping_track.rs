use std::{
    fs::{self, File},
    io::{BufReader, Read, Seek},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use cpal::ErrorKind;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, decoder::LoopedDecoder};

/// A streamed local track that can hold its position while the timer is paused.
pub(crate) struct LoopingTrack {
    player: Player,
    _output: MixerDeviceSink,
    output_failed: Arc<AtomicBool>,
}

impl LoopingTrack {
    pub(crate) fn check(path: &Path) -> Result<(), &'static str> {
        let mut audio = decode_file(path)?;
        audio
            .next()
            .map(|_| ())
            .ok_or("This file has no playable audio. Choose another file.")
    }

    pub(crate) fn open(path: &Path) -> Result<Self, &'static str> {
        let audio = decode_file(path)?;
        let output_failed = Arc::new(AtomicBool::new(false));
        let failed = Arc::clone(&output_failed);
        let mut output = DeviceSinkBuilder::from_default_device()
            .and_then(|builder| {
                builder
                    .with_error_callback(move |error| {
                        if !matches!(error.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                            failed.store(true, Ordering::Relaxed);
                        }
                    })
                    .open_stream()
            })
            .map_err(|error| {
                eprintln!("Couldn't open audio output: {error}");
                "No audio output is available. Check your output device."
            })?;
        output.log_on_drop(false);
        let player = Player::connect_new(output.mixer());
        player.pause();
        player.append(audio);
        Ok(Self {
            player,
            _output: output,
            output_failed,
        })
    }

    pub(crate) fn set_playing(&self, volume: Option<u8>) {
        if let Some(volume) = volume {
            self.player.set_volume(f32::from(volume) / 100.);
            self.player.play();
        } else {
            self.player.pause();
        }
    }

    pub(crate) fn failure(&self) -> Option<&'static str> {
        if self.output_failed.load(Ordering::Relaxed) {
            Some("Audio output was interrupted. Check your output device.")
        } else if self.player.empty() {
            Some("This track stopped playing. Choose it again or select another sound.")
        } else {
            None
        }
    }
}

fn decode_file(path: &Path) -> Result<LoopedDecoder<BufReader<File>>, &'static str> {
    let unreadable = "Couldn’t open this track. Choose a file that’s still on your device.";
    let metadata = fs::metadata(path).map_err(|_| unreadable)?;
    if !metadata.is_file() {
        return Err(unreadable);
    }
    let file = File::open(path).map_err(|_| unreadable)?;
    decode_loop(BufReader::new(file), metadata.len()).map_err(|error| {
        eprintln!("Couldn't decode selected audio: {error}");
        "Can’t play this file. Choose an MP3, WAV, FLAC, Ogg Vorbis, or AAC/M4A file."
    })
}

fn decode_loop<R: Read + Seek + Send + Sync + 'static>(
    input: R,
    length: u64,
) -> Result<LoopedDecoder<R>, rodio::decoder::DecoderError> {
    Decoder::builder()
        .with_data(input)
        .with_byte_len(length)
        .with_gapless(true)
        .build_looped()
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::decode_loop;

    #[test]
    fn repeats_a_nonempty_wav_without_loading_the_whole_track() {
        let mut wave = b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        wave.extend_from_slice(&8000_u32.to_le_bytes());
        wave.extend_from_slice(&16_000_u32.to_le_bytes());
        wave.extend_from_slice(b"\x02\0\x10\0data\x08\0\0\0");
        for pcm in [8192_i16, -8192, 4096, -4096] {
            wave.extend_from_slice(&pcm.to_le_bytes());
        }
        let length = wave.len() as u64;
        let samples: Vec<_> = decode_loop(Cursor::new(wave), length)
            .expect("In-memory WAV with four mono samples is valid")
            .take(12)
            .collect();
        assert_eq!(samples, [0.25, -0.25, 0.125, -0.125].repeat(3));
    }

    #[test]
    fn rejects_non_audio_data() {
        let text = b"A document, not a track.";
        assert!(
            decode_loop(Cursor::new(text), text.len() as u64).is_err(),
            "The file picker can return types that cannot be played"
        );
    }
}
