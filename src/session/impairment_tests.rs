//! End-to-end voice session tests over impaired UDP links.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::time::sleep;

use super::tests::*;
use super::*;
use crate::codec::tests::tone;
use crate::impairment::{Delivery, Impairments, Network};
use tokio::task::JoinHandle;
use tokio::time::timeout;

const FRAMES: usize = 60;

/// Passes numbered Opus frames through `impairments` to a live session and
/// checks that playback matches the frames expected to be accepted.
async fn check_playback(impairments: Impairments, seed: u64) -> usize {
    let (mut peer, mut remote) = Remote::connect().await;
    let mut encoder = Encoder::new().unwrap();
    let mut network = Network::new(impairments, seed);

    let mut payloads = Vec::new();
    let mut arrivals = Vec::new();
    for index in 0..FRAMES {
        let payload = encoder.encode(&tone(index)).unwrap();
        let packet = remote.transport.encrypt(&payload).unwrap();
        arrivals.extend(network.send(&packet));
        payloads.push(payload);
    }
    arrivals.extend(network.flush());

    let mut decoder = Decoder::new().unwrap();
    let mut expected = Vec::new();
    let mut next = 0;
    for arrival in &arrivals {
        if !arrival.corrupted && arrival.index >= next {
            next = arrival.index + 1;
            expected.push(decoder.decode(&payloads[arrival.index]).unwrap());
        }
    }

    // Send in small batches so the socket buffer cannot overflow.
    for batch in arrivals.chunks(10) {
        for arrival in batch {
            remote.send(&arrival.packet).await;
        }
        sleep(Duration::from_millis(5)).await;
    }

    for (position, frame) in expected.iter().enumerate() {
        let played = recv(&mut peer.played).await;
        assert!(played == *frame, "frame {position} differs");
    }
    assert!(timeout(QUIET, peer.played.recv()).await.is_err());
    peer.stop().await.unwrap();
    expected.len()
}

#[tokio::test]
async fn plays_surviving_frames_under_loss() {
    let lossy = Impairments {
        loss: 20,
        burst: 5,
        burst_every: 25,
        ..Default::default()
    };
    let played = check_playback(lossy, 11).await;
    assert!(played > 0 && played < FRAMES);
}

#[tokio::test]
async fn plays_duplicated_and_reordered_frames_once() {
    let messy = Impairments {
        duplicate: 50,
        reorder: 20,
        ..Default::default()
    };
    let played = check_playback(messy, 12).await;
    assert!(played > 0 && played < FRAMES);
}

#[tokio::test]
async fn skips_corrupted_frames() {
    let corrupting = Impairments {
        corrupt: 30,
        ..Default::default()
    };
    let played = check_playback(corrupting, 13).await;
    assert!(played > 0 && played < FRAMES);
}

/// A UDP relay between two sessions that impairs traffic in both directions.
struct Relay {
    addr: SocketAddr,
    outage: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Relay {
    async fn start(a: SocketAddr, b: SocketAddr, impairments: Impairments) -> Self {
        let (socket, addr) = socket().await;
        let socket = Arc::new(socket);
        let outage = Arc::new(AtomicBool::new(false));
        let down = outage.clone();

        let task = tokio::spawn(async move {
            let mut networks = [Network::new(impairments, 21), Network::new(impairments, 22)];
            let mut buffer = [0; 2048];
            loop {
                let (length, sender) = socket.recv_from(&mut buffer).await.unwrap();
                if down.load(Ordering::SeqCst) {
                    continue;
                }
                let (side, target) = if sender == a { (0, b) } else { (1, a) };
                for Delivery { delay, packet, .. } in networks[side].send(&buffer[..length]) {
                    if delay.is_zero() {
                        socket.send_to(&packet, target).await.unwrap();
                    } else {
                        let socket = socket.clone();
                        tokio::spawn(async move {
                            sleep(delay).await;
                            let _ = socket.send_to(&packet, target).await;
                        });
                    }
                }
            }
        });
        Self { addr, outage, task }
    }

    fn set_outage(&self, down: bool) {
        self.outage.store(down, Ordering::SeqCst);
    }
}

async fn relayed_pair(impairments: Impairments) -> (Peer, Peer, Relay) {
    let (a, a_addr) = socket().await;
    let (b, b_addr) = socket().await;
    let relay = Relay::start(a_addr, b_addr, impairments).await;
    (
        Peer::start(a, relay.addr, key(1)),
        Peer::start(b, relay.addr, key(1)),
        relay,
    )
}

#[tokio::test]
async fn peers_talk_both_ways_with_delay_and_jitter() {
    let slow = Impairments {
        delay: Duration::from_millis(30),
        jitter: Duration::from_millis(10),
        ..Default::default()
    };
    let (mut a, mut b, _relay) = relayed_pair(slow).await;
    let from_a = a.press().await;
    let from_b = b.press().await;

    let started = Instant::now();
    talk(&from_a, &mut b).await;
    assert!(started.elapsed() >= slow.delay);
    talk(&from_b, &mut a).await;

    a.stop().await.unwrap();
    b.stop().await.unwrap();
}

#[tokio::test]
async fn handshake_recovers_when_first_packets_are_lost() {
    let lossy_start = Impairments {
        burst: 1,
        burst_every: 1_000,
        ..Default::default()
    };
    let (mut a, mut b, _relay) = relayed_pair(lossy_start).await;
    let capture = a.press().await;
    talk(&capture, &mut b).await;
    a.stop().await.unwrap();
    b.stop().await.unwrap();
}

#[tokio::test]
async fn audio_resumes_after_an_outage() {
    let (mut a, mut b, relay) = relayed_pair(Impairments::default()).await;
    let capture = a.press().await;
    talk(&capture, &mut b).await;

    relay.set_outage(true);
    sleep(Duration::from_millis(50)).await;
    while b.played.try_recv().is_ok() {}
    for index in 0..10 {
        capture.send(tone(index)).await.unwrap();
    }
    assert!(timeout(QUIET, b.played.recv()).await.is_err());

    relay.set_outage(false);
    talk(&capture, &mut b).await;

    // Shut down while the network is down and audio is still being sent.
    relay.set_outage(true);
    capture.send(tone(0)).await.unwrap();
    a.stop().await.unwrap();
    b.stop().await.unwrap();
}
