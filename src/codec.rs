//! Opus encoding and decoding of fixed-size voice frames.

use std::io;
use std::num::NonZeroU32;

use opus1::{Application, Bitrate, Channels, OpusDecoder, OpusEncoder, SampleRate};

/// Samples in one 20 ms frame of 16 kHz mono, signed 16-bit PCM.
pub const FRAME_SAMPLES: usize = 320;
/// One frame of uncompressed audio.
pub type Frame = [i16; FRAME_SAMPLES];

/// Upper bound for one encoded frame, well below the 640 bytes of raw audio.
pub const MAX_ENCODED_BYTES: usize = 256;

const BITRATE: NonZeroU32 = NonZeroU32::new(24_000).unwrap();

pub struct Encoder {
    inner: OpusEncoder,
}

impl Encoder {
    pub fn new() -> io::Result<Self> {
        let mut inner = OpusEncoder::new(SampleRate::Hz16000, Channels::Mono, Application::Voip)
            .map_err(|error| io::Error::other(format!("cannot create Opus encoder: {error}")))?;
        inner.set_bitrate(Bitrate::BitsPerSecond(BITRATE));
        // Constant bitrate keeps packet sizes from revealing speech patterns.
        inner.set_vbr(false);
        Ok(Self { inner })
    }

    pub fn encode(&mut self, frame: &Frame) -> Result<Vec<u8>, String> {
        let mut output = vec![0_u8; MAX_ENCODED_BYTES];
        let length = self
            .inner
            .encode_i16(frame, FRAME_SAMPLES, &mut output)
            .map_err(|error| format!("Opus encoder failed: {error}"))?;
        output.truncate(length);
        Ok(output)
    }

    /// Forgets audio from an earlier transmission.
    pub fn reset(&mut self) {
        self.inner.reset_state();
    }
}

pub struct Decoder {
    inner: OpusDecoder,
}

impl Decoder {
    pub fn new() -> io::Result<Self> {
        let inner = OpusDecoder::new(SampleRate::Hz16000, Channels::Mono)
            .map_err(|error| io::Error::other(format!("cannot create Opus decoder: {error}")))?;
        Ok(Self { inner })
    }

    pub fn decode(&mut self, packet: &[u8]) -> Result<Frame, String> {
        if packet.is_empty() {
            return Err("Opus packet is empty".to_owned());
        }
        if packet.len() > MAX_ENCODED_BYTES {
            return Err("Opus packet is too large".to_owned());
        }
        let samples = self
            .inner
            .nb_samples(packet)
            .map_err(|error| format!("Opus decoder rejected packet: {error}"))?;
        if samples != FRAME_SAMPLES {
            return Err("Opus packet has the wrong frame length".to_owned());
        }

        let mut frame = [0_i16; FRAME_SAMPLES];
        let decoded = self
            .inner
            .decode_i16(packet, FRAME_SAMPLES, &mut frame)
            .map_err(|error| format!("Opus decoder failed: {error}"))?;
        if decoded != FRAME_SAMPLES {
            return Err("Opus decoder returned the wrong frame length".to_owned());
        }
        Ok(frame)
    }
}

#[cfg(test)]
pub mod tests {
    use super::{Decoder, Encoder, FRAME_SAMPLES, Frame, MAX_ENCODED_BYTES};
    use opus1::{Application, Channels, OpusEncoder, SampleRate};

    /// A 300 Hz tone, continuing across consecutive frames.
    pub fn tone(index: usize) -> Frame {
        std::array::from_fn(|i| {
            let t = (index * FRAME_SAMPLES + i) as f32 / 16_000.0;
            ((t * 300.0 * std::f32::consts::TAU).sin() * 8_000.0) as i16
        })
    }

    pub fn peak(frame: &Frame) -> u16 {
        frame
            .iter()
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap()
    }

    #[test]
    fn encoded_frames_decode_to_audio_of_the_same_length() {
        let mut encoder = Encoder::new().unwrap();
        let mut decoder = Decoder::new().unwrap();
        let mut decoded = [0; FRAME_SAMPLES];
        for index in 0..10 {
            let packet = encoder.encode(&tone(index)).unwrap();
            assert_eq!(decoder.inner.nb_samples(&packet).unwrap(), FRAME_SAMPLES);
            decoded = decoder.decode(&packet).unwrap();
        }
        assert!(peak(&decoded) > 2_000, "decoded audio is too quiet");
    }

    #[test]
    fn encoded_frames_are_smaller_than_raw_audio() {
        let mut encoder = Encoder::new().unwrap();
        let mut noise = 1_u32;
        let noisy: Frame = std::array::from_fn(|_| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 16) as i16
        });
        for frame in [tone(0), [0; FRAME_SAMPLES], noisy] {
            let packet = encoder.encode(&frame).unwrap();
            assert!(!packet.is_empty());
            assert!(packet.len() <= MAX_ENCODED_BYTES);
            assert!(packet.len() < size_of::<Frame>());
        }
    }

    #[test]
    fn rejects_malformed_packets() {
        let mut decoder = Decoder::new().unwrap();
        assert!(decoder.decode(&[]).is_err());
        assert!(decoder.decode(&[0; MAX_ENCODED_BYTES + 1]).is_err());
        // A multi-frame packet without its frame count.
        let error = decoder.decode(&[0x0b]).unwrap_err();
        assert!(error.contains("Opus decoder"), "{error}");
        // Two 10 ms frames of equal length, but an odd number of bytes.
        let error = decoder.decode(&[0x01, 0x00, 0x00, 0x00]).unwrap_err();
        assert!(error.contains("Opus decoder"), "{error}");
    }

    #[test]
    fn rejects_other_frame_lengths() {
        let mut encoder =
            OpusEncoder::new(SampleRate::Hz16000, Channels::Mono, Application::Voip).unwrap();
        let mut packet = [0_u8; MAX_ENCODED_BYTES];
        let length = encoder.encode_i16(&[0; 160], 160, &mut packet).unwrap();
        let mut decoder = Decoder::new().unwrap();
        assert!(decoder.decode(&packet[..length]).is_err());
    }
}
