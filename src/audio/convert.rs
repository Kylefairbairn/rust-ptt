//! Converts between device audio and 16 kHz mono for backends that cannot.

use super::buffers::{CaptureBuffer, PlaybackBuffer};

const VOICE_RATE: u64 = 16_000;

pub struct InputConverter {
    channels: usize,
    rate: u64,
    /// Progress toward the next output sample, in units of 1/16000 input sample.
    phase: u64,
    sum: f32,
    count: u32,
    output: CaptureBuffer,
}

impl InputConverter {
    pub fn new(channels: u16, rate: u32, output: CaptureBuffer) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            rate: u64::from(rate.max(1)),
            phase: 0,
            sum: 0.0,
            count: 0,
            output,
        }
    }

    /// Accepts interleaved samples in the range -1.0 to 1.0.
    pub fn push(&mut self, samples: impl IntoIterator<Item = f32>) {
        let mut mixed = 0.0;
        let mut filled = 0;
        for sample in samples {
            mixed += sample;
            filled += 1;
            if filled < self.channels {
                continue;
            }
            self.push_mono(mixed / self.channels as f32);
            mixed = 0.0;
            filled = 0;
        }
    }

    fn push_mono(&mut self, sample: f32) {
        self.sum += sample;
        self.count += 1;
        self.phase += VOICE_RATE;
        if self.phase < self.rate {
            return;
        }
        // Averaging the input samples in each interval reduces aliasing.
        let value = (self.sum / self.count as f32).clamp(-1.0, 1.0);
        let bytes = ((value * f32::from(i16::MAX)) as i16).to_le_bytes();
        while self.phase >= self.rate {
            self.phase -= self.rate;
            self.output.push(&bytes);
        }
        self.sum = 0.0;
        self.count = 0;
    }
}

/// Resamples 16 kHz mono playback to the device rate by linear interpolation.
pub struct OutputConverter {
    channels: usize,
    rate: u64,
    /// Position between `previous` and `next`, in units of 1/`rate` sample.
    phase: u64,
    previous: f32,
    next: f32,
    source: PlaybackBuffer,
}

impl OutputConverter {
    pub fn new(channels: u16, rate: u32, source: PlaybackBuffer) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            rate: u64::from(rate.max(1)),
            phase: 0,
            previous: 0.0,
            next: 0.0,
            source,
        }
    }

    /// Fills an interleaved buffer, repeating each sample on every channel.
    pub fn fill<T>(&mut self, output: &mut [T], mut convert: impl FnMut(f32) -> T) {
        let mut bytes = self.source.lock();
        for frame in output.chunks_mut(self.channels) {
            while self.phase >= self.rate {
                self.phase -= self.rate;
                self.previous = self.next;
                let low = bytes.pop_front().unwrap_or(0);
                let high = bytes.pop_front().unwrap_or(0);
                self.next = f32::from(i16::from_le_bytes([low, high])) / 32_768.0;
            }
            let fraction = self.phase as f32 / self.rate as f32;
            let value = self.previous + (self.next - self.previous) * fraction;
            for slot in frame {
                *slot = convert(value);
            }
            self.phase += VOICE_RATE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::Frame;

    fn convert(channels: u16, rate: u32, millis: u32, sample: f32) -> Vec<Frame> {
        let (buffer, mut frames) = CaptureBuffer::new();
        let mut converter = InputConverter::new(channels, rate, buffer);
        let count = rate * millis / 1000 * u32::from(channels);
        converter.push((0..count).map(|_| sample));
        std::iter::from_fn(|| frames.try_recv().ok()).collect()
    }

    #[test]
    fn converts_common_device_formats() {
        for (channels, rate) in [(1, 8_000), (1, 16_000), (2, 44_100), (2, 48_000)] {
            let frames = convert(channels, rate, 100, 0.5);
            assert_eq!(frames.len(), 5, "{rate} Hz");
            assert!(frames[0].iter().all(|&s| (s - 16_383).abs() <= 1));
        }
    }

    #[test]
    fn mixes_channels_and_clips() {
        let (buffer, mut frames) = CaptureBuffer::new();
        let mut converter = InputConverter::new(2, 16_000, buffer);
        converter.push([0.5, -0.5].repeat(320));
        assert!(frames.try_recv().unwrap().iter().all(|&s| s == 0));

        let frames = convert(1, 16_000, 20, 3.0);
        assert_eq!(frames[0][0], i16::MAX);
    }

    #[test]
    fn converts_playback_to_device_formats() {
        for (channels, rate) in [(1, 8_000), (2, 16_000), (2, 44_100), (6, 48_000)] {
            let buffer = PlaybackBuffer::default();
            buffer.push(&[16_384; 320]);
            let mut converter = OutputConverter::new(channels, rate, buffer.clone());
            let per_frame = (rate / 50) as usize * usize::from(channels);

            let mut output = vec![0.0; per_frame];
            converter.fill(&mut output, |value| value);
            assert_eq!(output[per_frame - 1], 0.5, "{rate} Hz");
            assert!(buffer.lock().len() <= 4);

            converter.fill(&mut output, |value| value);
            assert_eq!(output[per_frame - 1], 0.0);
        }
    }
}
