//! Voice session between two peers: push-to-talk, audio, codec, and transport.

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};
use tracing::{debug, info, warn};

use crate::audio::AudioDevice;
use crate::codec::{Decoder, Encoder, Frame};
use crate::parse_ptt_command;
use crate::ptt::{PttEvent, PushToTalk};
use crate::transport::{MAX_PACKET_BYTES, SecureTransport};

const TICK: Duration = Duration::from_secs(1);
/// Silence after which received audio counts as stopped.
const PLAYBACK_IDLE: Duration = Duration::from_millis(500);
/// Minimum time between warnings caused by individual packets.
const WARNING_INTERVAL: Duration = Duration::from_secs(5);
/// Time without captured audio after which the microphone counts as stalled.
const CAPTURE_STALL: Duration = Duration::from_secs(5);

struct Session<A> {
    socket: UdpSocket,
    peer: SocketAddr,
    audio: A,
    transport: SecureTransport,
    encoder: Encoder,
    decoder: Decoder,
    ptt: PushToTalk,
    capture: Option<mpsc::Receiver<Frame>>,
    last_captured: Instant,
    last_played: Option<Instant>,
    last_warning: Option<Instant>,
    reported_give_up: bool,
}

/// Runs voice mode until `shutdown` completes or input ends.
pub async fn run(
    socket: UdpSocket,
    peer: SocketAddr,
    audio: impl AudioDevice,
    transport: SecureTransport,
    mut input: mpsc::Receiver<io::Result<String>>,
    shutdown: impl Future<Output = io::Result<()>>,
) -> io::Result<()> {
    let mut session = Session {
        socket,
        peer,
        audio,
        transport,
        encoder: Encoder::new()?,
        decoder: Decoder::new()?,
        ptt: PushToTalk::default(),
        capture: None,
        last_captured: Instant::now(),
        last_played: None,
        last_warning: None,
        reported_give_up: false,
    };
    info!(state = ?session.ptt.state(), "voice mode enabled");

    // Racing the whole loop against shutdown keeps Ctrl+C responsive even
    // while an audio device call is pending.
    tokio::select! {
        result = shutdown => {
            result?;
            info!("shutdown requested");
        }
        result = session.run_loop(&mut input) => result?,
    }
    // Dropping the session closes its audio streams without waiting on the
    // audio server.
    if session.capture.is_some() {
        info!("audio capture stopped");
    }
    Ok(())
}

async fn next_frame(capture: &mut Option<mpsc::Receiver<Frame>>) -> Option<Frame> {
    match capture {
        Some(frames) => frames.recv().await,
        None => std::future::pending().await,
    }
}

impl<A: AudioDevice> Session<A> {
    async fn run_loop(&mut self, input: &mut mpsc::Receiver<io::Result<String>>) -> io::Result<()> {
        let mut buffer = [0_u8; MAX_PACKET_BYTES + 1];
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                line = input.recv() => match line {
                    Some(Ok(line)) => self.handle_input(&line).await?,
                    Some(Err(error)) => {
                        warn!(%error, "standard input read failed");
                        return Err(error);
                    }
                    None => {
                        info!("standard input closed");
                        return Ok(());
                    }
                },
                frame = next_frame(&mut self.capture) => match frame {
                    Some(frame) => {
                        self.last_captured = Instant::now();
                        self.send_frame(&frame).await;
                    }
                    None => self.abandon_capture("audio input device stopped").await,
                },
                result = self.socket.recv_from(&mut buffer) => match result {
                    Ok((length, sender)) => self.handle_packet(&buffer[..length], sender).await,
                    Err(error) if crate::is_transient_udp_error(&error) => {
                        debug!(%error, "ignored receive error");
                    }
                    Err(error) => return Err(error),
                },
                _ = tick.tick() => self.tick().await?,
                error = self.audio.failure() => return Err(error),
            }
        }
    }

    /// Logs at most one warning per interval for repeated per-packet problems.
    fn warn_limited(&mut self, reason: &str, message: &'static str) {
        let now = Instant::now();
        if self
            .last_warning
            .is_none_or(|last| now - last >= WARNING_INTERVAL)
        {
            self.last_warning = Some(now);
            warn!(%reason, "{message}");
        } else {
            debug!(%reason, "{message}");
        }
    }

    async fn send(&mut self, packet: &[u8]) {
        if let Err(error) = self.socket.send_to(packet, self.peer).await {
            self.warn_limited(&error.to_string(), "packet was not sent");
        }
    }

    async fn poll_handshake(&mut self) -> io::Result<()> {
        if let Some(packet) = self.transport.poll().map_err(io::Error::other)? {
            self.send(&packet).await;
        } else if self.transport.gave_up() && !self.reported_give_up {
            self.reported_give_up = true;
            warn!(peer = %self.peer, "no secure session: start rust-ptt on the other side with the same key and matching addresses; it will connect when it starts, or type /press to retry");
        }
        Ok(())
    }

    async fn tick(&mut self) -> io::Result<()> {
        if self.capture.is_some() && self.last_captured.elapsed() >= CAPTURE_STALL {
            self.abandon_capture("no audio is coming from the microphone")
                .await;
        }
        if self
            .last_played
            .is_some_and(|last| last.elapsed() >= PLAYBACK_IDLE)
        {
            self.last_played = None;
            info!("audio playback stopped");
        }
        self.poll_handshake().await
    }

    async fn stop_capture(&mut self) {
        self.capture = None;
        if let Err(error) = self.audio.stop_capture().await {
            warn!(%error, "microphone did not close cleanly");
        }
    }

    /// Returns to idle after a microphone problem, keeping the session alive.
    async fn abandon_capture(&mut self, reason: &str) {
        self.stop_capture().await;
        let _ = self.ptt.handle(PttEvent::Release);
        warn!(%reason, state = ?self.ptt.state(), "stopped transmitting; type /press to try again");
    }

    async fn handle_input(&mut self, line: &str) -> io::Result<()> {
        let Some(event) = parse_ptt_command(line) else {
            if !line.is_empty() {
                warn!("voice mode accepts only /press and /release");
            }
            return Ok(());
        };
        // The loop may pick this command before noticing a stopped microphone.
        if self.capture.as_ref().is_some_and(|c| c.is_closed()) {
            self.abandon_capture("audio input device stopped").await;
        }
        match self.ptt.handle(event) {
            Ok(state) => info!(?event, ?state, "push-to-talk state changed"),
            Err(reason) => {
                warn!(?event, state = ?self.ptt.state(), %reason, "ignored push-to-talk command");
                return Ok(());
            }
        }

        match event {
            PttEvent::Press => {
                if !self.transport.is_established() {
                    warn!(peer = %self.peer, "not connected to the other side yet; make sure it is running, and audio will be sent once it connects");
                    if self.transport.gave_up() {
                        self.transport.retry();
                        self.reported_give_up = false;
                        self.poll_handshake().await?;
                    }
                }
                self.encoder.reset();
                match self.audio.start_capture().await {
                    Ok(capture) => {
                        self.capture = Some(capture);
                        self.last_captured = Instant::now();
                        info!("audio capture started");
                    }
                    Err(error) => self.abandon_capture(&error.to_string()).await,
                }
            }
            PttEvent::Release => {
                self.stop_capture().await;
                info!("audio capture stopped");
            }
        }
        Ok(())
    }

    async fn send_frame(&mut self, frame: &Frame) {
        if !self.ptt.can_send() || !self.transport.is_established() {
            return;
        }
        let packet = self
            .encoder
            .encode(frame)
            .and_then(|encoded| self.transport.encrypt(&encoded).map_err(str::to_owned));
        match packet {
            Ok(packet) => self.send(&packet).await,
            Err(reason) => self.warn_limited(&reason, "audio frame was not sent"),
        }
    }

    async fn handle_packet(&mut self, packet: &[u8], sender: SocketAddr) {
        if sender != self.peer {
            self.warn_limited(&format!("unexpected sender {sender}"), "ignored packet");
            return;
        }

        let was_established = self.transport.is_established();
        let received = match self.transport.receive(packet) {
            Ok(received) => received,
            Err(reason) => {
                self.warn_limited(reason, "ignored packet");
                return;
            }
        };
        if !was_established && self.transport.is_established() {
            info!(peer = %self.peer, "secure session established");
        }
        if let Some(reply) = received.reply {
            self.send(&reply).await;
        }
        let Some(payload) = received.payload else {
            return;
        };

        match self.decoder.decode(&payload) {
            Ok(frame) => {
                if self.last_played.is_none() {
                    info!("audio playback started");
                }
                self.last_played = Some(Instant::now());
                self.audio.play(&frame);
            }
            Err(reason) => self.warn_limited(&reason, "ignored audio packet"),
        }
    }
}

#[cfg(test)]
#[path = "session/impairment_tests.rs"]
mod impairment_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::tests::{peak, tone};
    use tokio::sync::oneshot;
    use tokio::task::JoinHandle;
    use tokio::time::timeout;

    const TIMEOUT: Duration = Duration::from_secs(5);
    pub(crate) const QUIET: Duration = Duration::from_millis(150);

    pub(crate) fn key(byte: u8) -> SecureTransport {
        SecureTransport::new(crate::transport::tests::test_key(byte))
    }

    pub(crate) struct FakeAudio {
        captures: mpsc::UnboundedSender<mpsc::Sender<Frame>>,
        played: mpsc::UnboundedSender<Frame>,
        fail_capture: bool,
    }

    impl AudioDevice for FakeAudio {
        async fn start_capture(&mut self) -> io::Result<mpsc::Receiver<Frame>> {
            if self.fail_capture {
                return Err(io::Error::other("cannot start audio capture"));
            }
            let (sender, receiver) = mpsc::channel(16);
            self.captures.send(sender).unwrap();
            Ok(receiver)
        }

        async fn stop_capture(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn play(&mut self, frame: &Frame) {
            let _ = self.played.send(*frame);
        }

        async fn failure(&self) -> io::Error {
            std::future::pending().await
        }
    }

    pub(crate) struct Peer {
        input: mpsc::Sender<io::Result<String>>,
        captures: mpsc::UnboundedReceiver<mpsc::Sender<Frame>>,
        pub(crate) played: mpsc::UnboundedReceiver<Frame>,
        shutdown: Option<oneshot::Sender<()>>,
        task: JoinHandle<io::Result<()>>,
    }

    impl Peer {
        pub(crate) fn start(
            socket: UdpSocket,
            peer: SocketAddr,
            transport: SecureTransport,
        ) -> Self {
            Self::start_with(socket, peer, transport, false)
        }

        fn start_with(
            socket: UdpSocket,
            peer: SocketAddr,
            transport: SecureTransport,
            fail_capture: bool,
        ) -> Self {
            let (captures_tx, captures) = mpsc::unbounded_channel();
            let (played_tx, played) = mpsc::unbounded_channel();
            let (input, input_rx) = mpsc::channel(16);
            let (shutdown, shutdown_rx) = oneshot::channel();
            let audio = FakeAudio {
                captures: captures_tx,
                played: played_tx,
                fail_capture,
            };
            let task = tokio::spawn(run(socket, peer, audio, transport, input_rx, async {
                let _ = shutdown_rx.await;
                Ok(())
            }));
            Self {
                input,
                captures,
                played,
                shutdown: Some(shutdown),
                task,
            }
        }

        pub(crate) async fn command(&self, line: &str) {
            self.input.send(Ok(line.to_owned())).await.unwrap();
        }

        pub(crate) async fn press(&mut self) -> mpsc::Sender<Frame> {
            self.command("/press").await;
            recv(&mut self.captures).await
        }

        pub(crate) async fn release(&self, capture: &mpsc::Sender<Frame>) {
            self.command("/release").await;
            timeout(TIMEOUT, capture.closed()).await.unwrap();
        }

        pub(crate) async fn stop(mut self) -> io::Result<()> {
            let _ = self.shutdown.take().unwrap().send(());
            timeout(TIMEOUT, self.task).await.unwrap().unwrap()
        }
    }

    pub(crate) async fn recv<T>(receiver: &mut mpsc::UnboundedReceiver<T>) -> T {
        timeout(TIMEOUT, receiver.recv()).await.unwrap().unwrap()
    }

    pub(crate) async fn socket() -> (UdpSocket, SocketAddr) {
        let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        (socket, addr)
    }

    pub(crate) async fn pair(key_a: u8, key_b: u8) -> (Peer, Peer) {
        let (a, a_addr) = socket().await;
        let (b, b_addr) = socket().await;
        (
            Peer::start(a, b_addr, key(key_a)),
            Peer::start(b, a_addr, key(key_b)),
        )
    }

    /// Feeds audio until the listener plays a frame, covering handshake time.
    pub(crate) async fn talk(capture: &mpsc::Sender<Frame>, listener: &mut Peer) {
        for index in 0..200 {
            capture.send(tone(index)).await.unwrap();
            if timeout(Duration::from_millis(20), listener.played.recv())
                .await
                .is_ok()
            {
                return;
            }
        }
        panic!("listener did not play any audio");
    }

    /// The far side of a session, driven by hand over a real socket.
    pub(crate) struct Remote {
        socket: UdpSocket,
        addr: SocketAddr,
        pub(crate) transport: SecureTransport,
    }

    impl Remote {
        pub(crate) async fn connect() -> (Peer, Self) {
            let (local, addr) = socket().await;
            let (socket, remote_addr) = socket().await;
            let peer = Peer::start(local, remote_addr, key(1));
            let mut remote = Self {
                socket,
                addr,
                transport: key(1),
            };
            while !remote.transport.is_established() {
                let packet = remote.recv().await;
                if let Some(reply) = remote.transport.receive(&packet).unwrap().reply {
                    remote.send(&reply).await;
                }
            }
            (peer, remote)
        }

        pub(crate) async fn recv(&self) -> Vec<u8> {
            let mut buffer = [0; 2048];
            let (length, _) = timeout(TIMEOUT, self.socket.recv_from(&mut buffer))
                .await
                .unwrap()
                .unwrap();
            buffer[..length].to_vec()
        }

        pub(crate) async fn send(&self, packet: &[u8]) {
            self.socket.send_to(packet, self.addr).await.unwrap();
        }

        pub(crate) async fn send_payload(&mut self, payload: &[u8]) {
            let packet = self.transport.encrypt(payload).unwrap();
            self.send(&packet).await;
        }
    }

    #[tokio::test]
    async fn audio_reaches_the_other_peer_in_both_states() {
        let (mut a, mut b) = pair(1, 1).await;
        let capture = a.press().await;

        talk(&capture, &mut b).await;
        let mut loudest = 0;
        for index in 0..10 {
            capture.send(tone(index)).await.unwrap();
            loudest = loudest.max(peak(&recv(&mut b.played).await));
        }
        assert!(loudest > 2_000, "played audio is too quiet");

        let other_capture = b.press().await;
        talk(&capture, &mut b).await;
        talk(&other_capture, &mut a).await;

        a.stop().await.unwrap();
        b.stop().await.unwrap();
    }

    #[tokio::test]
    async fn sends_opus_audio_only_while_transmitting() {
        let (mut peer, mut remote) = Remote::connect().await;
        assert!(timeout(QUIET, remote.recv()).await.is_err());
        assert!(peer.captures.try_recv().is_err());

        let capture = peer.press().await;
        capture.send(tone(0)).await.unwrap();
        let packet = remote.recv().await;
        assert!(packet.len() < size_of::<Frame>());
        let payload = remote.transport.receive(&packet).unwrap().payload.unwrap();
        Decoder::new().unwrap().decode(&payload).unwrap();

        peer.release(&capture).await;
        assert!(capture.send(tone(1)).await.is_err());
        assert!(timeout(QUIET, remote.recv()).await.is_err());
        peer.stop().await.unwrap();
    }

    #[tokio::test]
    async fn ignores_invalid_packets_and_other_senders() {
        let (mut peer, mut remote) = Remote::connect().await;
        let encoded = Encoder::new().unwrap().encode(&tone(0)).unwrap();

        remote.send(&encoded).await;
        remote.send(&[3; MAX_PACKET_BYTES + 100]).await;
        remote.send_payload(&[0x0b, 0x00]).await;
        let (stranger, _) = socket().await;
        let valid = remote.transport.encrypt(&encoded).unwrap();
        stranger.send_to(&valid, remote.addr).await.unwrap();
        assert!(timeout(QUIET, peer.played.recv()).await.is_err());

        // The same packet is accepted from the configured peer, once.
        remote.send(&valid).await;
        remote.send(&valid).await;
        recv(&mut peer.played).await;
        assert!(timeout(QUIET, peer.played.recv()).await.is_err());
        peer.stop().await.unwrap();
    }

    #[tokio::test]
    async fn peers_with_different_keys_exchange_no_audio() {
        let (mut a, mut b) = pair(1, 2).await;
        let capture = a.press().await;
        for index in 0..10 {
            capture.send(tone(index)).await.unwrap();
        }
        assert!(timeout(QUIET, b.played.recv()).await.is_err());
        a.stop().await.unwrap();
        b.stop().await.unwrap();
    }

    #[tokio::test]
    async fn shuts_down_in_both_states() {
        let (mut peer, _remote) = Remote::connect().await;
        peer.stop().await.unwrap();

        (peer, _) = Remote::connect().await;
        let capture = peer.press().await;
        peer.stop().await.unwrap();
        assert!(capture.is_closed());
    }

    #[tokio::test]
    async fn keeps_running_after_capture_errors() {
        let (local, addr) = socket().await;
        let (socket, remote_addr) = socket().await;
        let mut peer = Peer::start_with(local, remote_addr, key(1), true);
        let mut remote = Remote {
            socket,
            addr,
            transport: key(1),
        };
        while !remote.transport.is_established() {
            let packet = remote.recv().await;
            if let Some(reply) = remote.transport.receive(&packet).unwrap().reply {
                remote.send(&reply).await;
            }
        }
        peer.command("/press").await;
        peer.command("/press").await;
        // Playback still works after the microphone failed to open.
        let encoded = Encoder::new().unwrap().encode(&tone(0)).unwrap();
        remote.send_payload(&encoded).await;
        recv(&mut peer.played).await;
        peer.stop().await.unwrap();

        // A microphone that stops mid-transmission can be opened again.
        let (mut peer, _remote) = Remote::connect().await;
        drop(peer.press().await);
        let _capture = peer.press().await;
        peer.stop().await.unwrap();
    }
}
