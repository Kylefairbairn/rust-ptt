//! Native audio through `cpal`: WASAPI on Windows and CoreAudio on macOS.

use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, Stream};
use tokio::sync::{mpsc, watch};

use super::AudioDevice;
use super::buffers::{CaptureBuffer, PlaybackBuffer};
use super::convert::{InputConverter, OutputConverter};
use crate::codec::Frame;

const TIMEOUT: Duration = Duration::from_secs(5);

/// Calls a generic stream opener with the device's sample type.
macro_rules! with_sample_type {
    ($supported:expr, $open:ident, $action:expr, $($arg:expr),*) => {
        match $supported.sample_format() {
            SampleFormat::F32 => $open::<f32>($($arg),*),
            SampleFormat::I16 => $open::<i16>($($arg),*),
            SampleFormat::I32 => $open::<i32>($($arg),*),
            SampleFormat::U16 => $open::<u16>($($arg),*),
            SampleFormat::U8 => $open::<u8>($($arg),*),
            other => Err(io::Error::other(format!(
                "{}: unsupported sample format {other}",
                $action
            ))),
        }
    };
}

pub struct DefaultAudio {
    _playback: Stream,
    playback_buffer: PlaybackBuffer,
    failure: watch::Receiver<Option<String>>,
    capture: Option<Stream>,
}

fn error(action: &str, error: cpal::Error) -> io::Error {
    let hint = if error.kind() == ErrorKind::PermissionDenied {
        if cfg!(windows) {
            " (allow microphone access for desktop apps in Windows privacy settings)"
        } else {
            " (allow microphone access in System Settings > Privacy & Security > Microphone)"
        }
    } else {
        ""
    };
    io::Error::other(format!("{action}: {error}{hint}"))
}

/// Errors after which a stream keeps working.
fn is_recoverable(error: &cpal::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied
    )
}

fn default_input() -> io::Result<Device> {
    cpal::default_host().default_input_device().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "cannot find default audio input device: connect a microphone",
        )
    })
}

impl DefaultAudio {
    pub async fn open() -> io::Result<Self> {
        // Check the input device now, but capture only while transmitting.
        default_input()?;

        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("{PLAYBACK}: connect speakers or headphones"),
                )
            })?;
        // Use the device's own format and convert in software, because not
        // every platform converts for us.
        let supported = device
            .default_output_config()
            .map_err(|e| error(PLAYBACK, e))?;
        let config = supported.config();
        let playback_buffer = PlaybackBuffer::default();
        let converter =
            OutputConverter::new(config.channels, config.sample_rate, playback_buffer.clone());
        let (failed, failure) = watch::channel(None);
        let playback = with_sample_type!(
            supported,
            open_playback,
            PLAYBACK,
            &device,
            config,
            converter,
            failed
        )?;

        Ok(Self {
            _playback: playback,
            playback_buffer,
            failure,
            capture: None,
        })
    }
}

const PLAYBACK: &str = "cannot open default audio output device";

fn open_playback<T>(
    device: &Device,
    config: cpal::StreamConfig,
    mut converter: OutputConverter,
    failed: watch::Sender<Option<String>>,
) -> io::Result<Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let stream = device
        .build_output_stream(
            config,
            move |output: &mut [T], _: &cpal::OutputCallbackInfo| {
                converter.fill(output, T::from_sample);
            },
            move |error| {
                if !is_recoverable(&error) {
                    failed.send_replace(Some(error.to_string()));
                }
            },
            Some(TIMEOUT),
        )
        .map_err(|e| error(PLAYBACK, e))?;
    stream.play().map_err(|e| error(PLAYBACK, e))?;
    Ok(stream)
}

const CAPTURE: &str = "cannot start audio capture";

fn open_capture<T>(
    device: &Device,
    config: cpal::StreamConfig,
) -> io::Result<(Stream, mpsc::Receiver<Frame>)>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let (buffer, receiver) = CaptureBuffer::new();
    let converter = Arc::new(Mutex::new(Some(InputConverter::new(
        config.channels,
        config.sample_rate,
        buffer,
    ))));
    let on_error = converter.clone();
    let stream = device
        .build_input_stream(
            config,
            move |input: &[T], _: &cpal::InputCallbackInfo| {
                let mut guard = converter.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(converter) = guard.as_mut() {
                    converter.push(input.iter().map(|&sample| f32::from_sample(sample)));
                }
            },
            move |error| {
                if !is_recoverable(&error) {
                    // Dropping the converter closes the channel.
                    on_error
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take();
                }
            },
            Some(TIMEOUT),
        )
        .map_err(|e| error(CAPTURE, e))?;
    stream.play().map_err(|e| error(CAPTURE, e))?;
    Ok((stream, receiver))
}

impl AudioDevice for DefaultAudio {
    async fn start_capture(&mut self) -> io::Result<mpsc::Receiver<Frame>> {
        // Look the device up again so a newly selected microphone is used.
        let device = default_input()?;
        let supported = device
            .default_input_config()
            .map_err(|e| error(CAPTURE, e))?;
        let (stream, receiver) = with_sample_type!(
            supported,
            open_capture,
            CAPTURE,
            &device,
            supported.config()
        )?;
        self.capture = Some(stream);
        Ok(receiver)
    }

    async fn stop_capture(&mut self) -> io::Result<()> {
        self.capture = None;
        Ok(())
    }

    fn play(&mut self, frame: &Frame) {
        self.playback_buffer.push(frame);
    }

    async fn failure(&self) -> io::Error {
        let mut failure = self.failure.clone();
        let reason = match failure.wait_for(Option::is_some).await {
            Ok(reason) => reason.clone().unwrap_or_default(),
            Err(_) => "stream closed".to_owned(),
        };
        io::Error::other(format!(
            "audio output device stopped: {reason} (check your speakers or headphones and restart rust-ptt)"
        ))
    }
}
