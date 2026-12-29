//! Audio capture and playback on the default devices.

use std::future::Future;
use std::io;

use tokio::sync::mpsc;

use crate::codec::Frame;

pub trait AudioDevice {
    /// Starts capturing. Each capture gets its own bounded channel, which
    /// closes if the input device stops.
    fn start_capture(&mut self) -> impl Future<Output = io::Result<mpsc::Receiver<Frame>>>;
    fn stop_capture(&mut self) -> impl Future<Output = io::Result<()>>;
    fn play(&mut self, frame: &Frame);
    /// Completes when the output device stops working.
    fn failure(&self) -> impl Future<Output = io::Error>;
}

mod buffers {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use tokio::sync::mpsc;

    use crate::codec::{FRAME_SAMPLES, Frame};

    /// Frames held in each direction (200 ms). Extra audio is dropped.
    pub const MAX_BUFFERED_FRAMES: usize = 10;
    pub const FRAME_BYTES: usize = FRAME_SAMPLES * 2;

    /// Splits captured little-endian PCM bytes into whole frames.
    pub struct CaptureBuffer {
        sender: mpsc::Sender<Frame>,
        pending: Vec<u8>,
    }

    impl CaptureBuffer {
        pub fn new() -> (Self, mpsc::Receiver<Frame>) {
            let (sender, receiver) = mpsc::channel(MAX_BUFFERED_FRAMES);
            let pending = Vec::with_capacity(FRAME_BYTES);
            (Self { sender, pending }, receiver)
        }
        pub fn push(&mut self, mut bytes: &[u8]) {
            while !bytes.is_empty() {
                let take = bytes.len().min(FRAME_BYTES - self.pending.len());
                let (now, rest) = bytes.split_at(take);
                self.pending.extend_from_slice(now);
                bytes = rest;

                if self.pending.len() == FRAME_BYTES {
                    let mut frame = [0_i16; FRAME_SAMPLES];
                    for (sample, pair) in frame.iter_mut().zip(self.pending.as_chunks::<2>().0) {
                        *sample = i16::from_le_bytes(*pair);
                    }
                    self.pending.clear();
                    // Drop the frame when the channel is full.
                    let _ = self.sender.try_send(frame);
                }
            }
        }
    }

    /// Bounded queue of little-endian PCM bytes waiting to be played.
    #[derive(Clone, Default)]
    pub struct PlaybackBuffer {
        bytes: Arc<Mutex<VecDeque<u8>>>,
    }

    impl PlaybackBuffer {
        pub fn lock(&self) -> MutexGuard<'_, VecDeque<u8>> {
            self.bytes.lock().unwrap_or_else(PoisonError::into_inner)
        }
        pub fn push(&self, frame: &Frame) {
            let mut bytes = self.lock();
            let limit = MAX_BUFFERED_FRAMES * FRAME_BYTES;
            let excess = (bytes.len() + FRAME_BYTES).saturating_sub(limit);
            bytes.drain(..excess);
            bytes.extend(frame.iter().flat_map(|sample| sample.to_le_bytes()));
        }

        /// Fills `output` with queued audio, padded with silence.
        #[cfg(any(all(unix, not(target_os = "macos")), test))]
        pub fn fill(&self, output: &mut [u8]) {
            let mut bytes = self.lock();
            let available = bytes.len().min(output.len());
            for (slot, byte) in output.iter_mut().zip(bytes.drain(..available)) {
                *slot = byte;
            }
            output[available..].fill(0);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn capture_assembles_frames_from_partial_chunks() {
            let (mut buffer, mut frames) = CaptureBuffer::new();
            let frame: Frame = std::array::from_fn(|i| i as i16 - 100);
            let bytes: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();

            buffer.push(&bytes[..101]);
            assert!(frames.try_recv().is_err());
            buffer.push(&bytes[101..]);
            assert_eq!(frames.try_recv().unwrap(), frame);
        }

        #[test]
        fn capture_buffer_is_bounded() {
            let (mut buffer, mut frames) = CaptureBuffer::new();
            buffer.push(&vec![0; FRAME_BYTES * (MAX_BUFFERED_FRAMES + 5) + 10]);
            let mut count = 0;
            while frames.try_recv().is_ok() {
                count += 1;
            }
            assert_eq!(count, MAX_BUFFERED_FRAMES);
            assert!(buffer.pending.len() < FRAME_BYTES);
        }

        #[test]
        fn playback_returns_queued_audio_then_silence() {
            let buffer = PlaybackBuffer::default();
            buffer.push(&[0x0102; FRAME_SAMPLES]);
            let mut output = vec![0xff; FRAME_BYTES + 4];
            buffer.fill(&mut output);
            assert_eq!(&output[..2], &[0x02, 0x01]);
            assert_eq!(&output[FRAME_BYTES..], &[0; 4]);
        }

        #[test]
        fn playback_buffer_is_bounded_and_keeps_newest_audio() {
            let buffer = PlaybackBuffer::default();
            for value in 0..(MAX_BUFFERED_FRAMES as i16 + 5) {
                buffer.push(&[value; FRAME_SAMPLES]);
            }
            assert_eq!(buffer.lock().len(), MAX_BUFFERED_FRAMES * FRAME_BYTES);
            let mut output = [0; 2];
            buffer.fill(&mut output);
            assert_eq!(i16::from_le_bytes(output), 5);
        }
    }
}

#[cfg(any(windows, target_os = "macos"))]
#[path = "audio/native.rs"]
mod backend;
#[cfg(any(windows, target_os = "macos", test))]
mod convert;

pub use backend::DefaultAudio;

#[cfg(all(unix, not(target_os = "macos")))]
mod backend {
    use std::error::Error;
    use std::future::Future;
    use std::io;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    use pulseaudio::protocol::stream::{BufferAttr, StreamFlags};
    use pulseaudio::protocol::{
        self, ChannelMap, PlaybackStreamParams, RecordStreamParams, SampleFormat, SampleSpec,
    };
    use pulseaudio::{AsPlaybackSource, Client, ClientError, PlaybackStream, RecordStream};
    use tokio::sync::mpsc;

    use super::AudioDevice;
    use super::buffers::{CaptureBuffer, FRAME_BYTES, MAX_BUFFERED_FRAMES, PlaybackBuffer};
    use crate::codec::Frame;

    const TIMEOUT: Duration = Duration::from_secs(5);
    const SPEC: SampleSpec = SampleSpec {
        format: SampleFormat::S16Le,
        channels: 1,
        sample_rate: 16_000,
    };

    pub struct DefaultAudio {
        client: Client,
        playback: PlaybackStream,
        playback_buffer: PlaybackBuffer,
        capture: Option<RecordStream>,
    }

    /// Advice appended when the audio server stops working.
    fn recovery_hint() -> &'static str {
        let wslg =
            pulseaudio::socket_path_from_env().is_some_and(|path| path.starts_with("/mnt/wslg"));
        if wslg {
            " (WSL audio has frozen; run `wsl --shutdown` in Windows PowerShell, \
             or use the Windows version of rust-ptt)"
        } else {
            " (restart the audio server and try again)"
        }
    }

    fn timed_out(action: &str) -> io::Error {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("{action}: audio server did not respond{}", recovery_hint()),
        )
    }

    fn describe(error: &ClientError) -> String {
        match error.source() {
            Some(source) => format!("{error}: {source}"),
            None => error.to_string(),
        }
    }

    async fn call<T>(
        action: &str,
        request: impl Future<Output = Result<T, ClientError>>,
    ) -> io::Result<T> {
        match tokio::time::timeout(TIMEOUT, request).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => Err(io::Error::other(format!("{action}: {}", describe(&error)))),
            Err(_) => Err(timed_out(action)),
        }
    }

    fn check_spec(action: &str, spec: &SampleSpec) -> io::Result<()> {
        if *spec == SPEC {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "{action}: device does not support 16 kHz mono audio"
            )))
        }
    }

    fn connect() -> io::Result<Client> {
        let action = "cannot open audio devices";
        let path = pulseaudio::socket_path_from_env().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{action}: no PulseAudio or PipeWire audio server found"),
            )
        })?;
        let io_error = |error| io::Error::other(format!("{action}: {error}"));
        let socket = UnixStream::connect(path).map_err(io_error)?;
        // PulseAudio requires a 256-byte cookie even when it does not check it.
        const COOKIE_BYTES: usize = 256;
        let cookie = pulseaudio::cookie_path_from_env()
            .and_then(|path| std::fs::read(path).ok())
            .filter(|cookie| cookie.len() == COOKIE_BYTES)
            .unwrap_or_else(|| vec![0; COOKIE_BYTES]);
        Client::new_unix(c"rust-ptt", socket, Some(cookie))
            .map_err(|error| io::Error::other(format!("{action}: {}", describe(&error))))
    }

    impl DefaultAudio {
        pub async fn open() -> io::Result<Self> {
            // Connect off the async runtime so Ctrl+C stays responsive.
            let (sender, receiver) = tokio::sync::oneshot::channel();
            std::thread::spawn(move || {
                let _ = sender.send(connect());
            });
            let client = tokio::time::timeout(TIMEOUT, receiver)
                .await
                .map_err(|_| timed_out("cannot open audio devices"))?
                .map_err(io::Error::other)??;
            // Check the input device now, but capture only while transmitting.
            call(
                "cannot find default audio input device",
                client.source_info_by_name(protocol::DEFAULT_SOURCE.to_owned()),
            )
            .await?;

            let action = "cannot open default audio output device";
            let params = PlaybackStreamParams {
                sample_spec: SPEC,
                channel_map: ChannelMap::mono(),
                sink_name: Some(protocol::DEFAULT_SINK.to_owned()),
                buffer_attr: BufferAttr {
                    max_length: (MAX_BUFFERED_FRAMES * FRAME_BYTES) as u32,
                    target_length: (3 * FRAME_BYTES) as u32,
                    minimum_request_length: FRAME_BYTES as u32,
                    ..Default::default()
                },
                flags: StreamFlags {
                    adjust_latency: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            let playback_buffer = PlaybackBuffer::default();
            let source = playback_buffer.clone();
            let callback = move |output: &mut [u8]| {
                source.fill(output);
                output.len()
            };
            let playback = call(
                action,
                client.create_playback_stream(params, callback.as_playback_source()),
            )
            .await?;
            check_spec(action, playback.sample_spec())?;

            Ok(Self {
                client,
                playback,
                playback_buffer,
                capture: None,
            })
        }
    }

    impl AudioDevice for DefaultAudio {
        async fn start_capture(&mut self) -> io::Result<mpsc::Receiver<Frame>> {
            let action = "cannot start audio capture";
            let params = RecordStreamParams {
                sample_spec: SPEC,
                channel_map: ChannelMap::mono(),
                source_name: Some(protocol::DEFAULT_SOURCE.to_owned()),
                buffer_attr: BufferAttr {
                    max_length: (MAX_BUFFERED_FRAMES * FRAME_BYTES) as u32,
                    fragment_size: FRAME_BYTES as u32,
                    ..Default::default()
                },
                flags: StreamFlags {
                    adjust_latency: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            let (mut buffer, receiver) = CaptureBuffer::new();
            let callback = move |bytes: &[u8]| buffer.push(bytes);
            let stream = call(action, self.client.create_record_stream(params, callback)).await?;
            check_spec(action, stream.sample_spec())?;
            self.capture = Some(stream);
            Ok(receiver)
        }

        async fn stop_capture(&mut self) -> io::Result<()> {
            match self.capture.take() {
                Some(stream) => call("cannot stop audio capture", stream.delete()).await,
                None => Ok(()),
            }
        }

        fn play(&mut self, frame: &Frame) {
            self.playback_buffer.push(frame);
        }

        async fn failure(&self) -> io::Error {
            // The playback callback never ends, so this only completes when
            // the connection to the audio server is lost.
            let _ = self.playback.source_eof().await;
            io::Error::other(format!(
                "lost connection to the audio server{}",
                recovery_hint()
            ))
        }
    }
}
