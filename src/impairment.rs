//! Deterministic network impairment simulation for tests.

use std::time::Duration;

use crate::transport::SecureTransport;
use crate::transport::tests::test_key;

/// Chances are percentages from 0 to 100.
#[derive(Debug, Clone, Copy, Default)]
pub struct Impairments {
    pub loss: u32,
    /// Drops this many packets at the start of every `burst_every` packets.
    pub burst: usize,
    pub burst_every: usize,
    pub duplicate: u32,
    pub reorder: u32,
    pub corrupt: u32,
    pub delay: Duration,
    /// Extra random delay of up to this much, added per packet.
    pub jitter: Duration,
}

/// A packet that survived the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    /// Position of the original packet in the order sent.
    pub index: usize,
    pub delay: Duration,
    pub corrupted: bool,
    pub packet: Vec<u8>,
}

pub struct Network {
    impairments: Impairments,
    state: u64,
    sent: usize,
    held: Option<Delivery>,
}

impl Network {
    pub fn new(impairments: Impairments, seed: u64) -> Self {
        Self {
            impairments,
            state: seed,
            sent: 0,
            held: None,
        }
    }

    /// SplitMix64, a small generator that is good enough for simulation.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn chance(&mut self, percent: u32) -> bool {
        percent > 0 && self.next() % 100 < u64::from(percent)
    }

    /// Sends one packet and returns the packets that now arrive, in order.
    pub fn send(&mut self, packet: &[u8]) -> Vec<Delivery> {
        let config = self.impairments;
        let index = self.sent;
        self.sent += 1;

        let in_burst = config.burst_every > 0 && index % config.burst_every < config.burst;
        if in_burst || self.chance(config.loss) {
            return Vec::new();
        }

        let jitter_micros = config.jitter.as_micros() as u64;
        let jitter = if jitter_micros > 0 {
            Duration::from_micros(self.next() % (jitter_micros + 1))
        } else {
            Duration::ZERO
        };
        let mut delivery = Delivery {
            index,
            delay: config.delay + jitter,
            corrupted: false,
            packet: packet.to_vec(),
        };
        if self.chance(config.corrupt) {
            let bit = (self.next() % (delivery.packet.len() as u64 * 8)) as usize;
            delivery.packet[bit / 8] ^= 1 << (bit % 8);
            delivery.corrupted = true;
        }

        if self.held.is_none() && self.chance(config.reorder) {
            // Hold this packet back until the next one has passed it.
            self.held = Some(delivery);
            return Vec::new();
        }

        let mut arrivals = vec![delivery.clone()];
        if self.chance(config.duplicate) {
            arrivals.push(delivery);
        }
        arrivals.extend(self.held.take());
        arrivals
    }

    /// Releases a packet still held back for reordering.
    pub fn flush(&mut self) -> Option<Delivery> {
        self.held.take()
    }
}

/// Two transports joined by independently impaired links.
struct Link {
    peers: [SecureTransport; 2],
    networks: [Network; 2],
}

impl Link {
    fn new(impairments: Impairments, seed: u64) -> Self {
        Self {
            peers: [
                SecureTransport::new(test_key(1)),
                SecureTransport::new(test_key(1)),
            ],
            networks: [
                Network::new(impairments, seed),
                Network::new(impairments, seed.wrapping_add(1_000)),
            ],
        }
    }

    fn connected(impairments: Impairments, seed: u64) -> Self {
        let mut link = Self::new(Impairments::default(), seed);
        link.tick();
        assert!(link.is_connected());
        link.networks = Self::new(impairments, seed).networks;
        link
    }

    fn is_connected(&self) -> bool {
        self.peers.iter().all(SecureTransport::is_established)
    }

    /// Delivers a packet from one side and returns accepted payloads.
    fn deliver(&mut self, from: usize, packet: &[u8]) -> Vec<Vec<u8>> {
        let arrivals = self.networks[from].send(packet);
        let mut payloads = Vec::new();
        for arrival in arrivals {
            payloads.extend(self.arrive(from, &arrival.packet));
        }
        payloads
    }

    fn arrive(&mut self, from: usize, packet: &[u8]) -> Vec<Vec<u8>> {
        let Ok(received) = self.peers[1 - from].receive(packet) else {
            return Vec::new();
        };
        if let Some(reply) = received.reply {
            self.deliver(1 - from, &reply);
        }
        received.payload.into_iter().collect()
    }

    fn tick(&mut self) {
        for side in 0..2 {
            if let Some(packet) = self.peers[side].poll().unwrap() {
                self.deliver(side, &packet);
            }
        }
    }

    /// Sends numbered payloads and returns the numbers that were accepted.
    fn stream(&mut self, count: u32) -> Vec<u32> {
        let mut accepted = Vec::new();
        for number in 0..count {
            let packet = self.peers[0].encrypt(&number.to_be_bytes()).unwrap();
            accepted.extend(self.deliver(0, &packet));
        }
        if let Some(arrival) = self.networks[0].flush() {
            accepted.extend(self.arrive(0, &arrival.packet));
        }
        accepted
            .into_iter()
            .map(|payload| u32::from_be_bytes(payload.try_into().unwrap()))
            .collect()
    }
}

fn simulate(impairments: Impairments, seed: u64, count: usize) -> Vec<Delivery> {
    let mut network = Network::new(impairments, seed);
    let mut arrivals: Vec<_> = (0..count).flat_map(|_| network.send(&[0; 32])).collect();
    arrivals.extend(network.flush());
    arrivals
}

fn combined() -> Impairments {
    Impairments {
        loss: 10,
        burst: 3,
        burst_every: 50,
        duplicate: 10,
        reorder: 10,
        corrupt: 5,
        delay: Duration::from_millis(20),
        jitter: Duration::from_millis(10),
    }
}

fn assert_once_in_order(accepted: &[u32]) {
    assert!(
        accepted.windows(2).all(|pair| pair[0] < pair[1]),
        "{accepted:?}"
    );
}

#[test]
fn same_seed_repeats_impairments() {
    let first = simulate(combined(), 7, 200);
    assert_eq!(first, simulate(combined(), 7, 200));
    assert_ne!(first, simulate(combined(), 8, 200));
}

#[test]
fn simulates_each_impairment() {
    let none = Impairments::default();

    let lost = simulate(Impairments { loss: 30, ..none }, 1, 1_000);
    assert!((600..800).contains(&lost.len()), "{}", lost.len());

    let burst = Impairments {
        burst: 2,
        burst_every: 5,
        ..none
    };
    let indexes: Vec<_> = simulate(burst, 1, 10).iter().map(|d| d.index).collect();
    assert_eq!(indexes, [2, 3, 4, 7, 8, 9]);

    let duplicated = Impairments {
        duplicate: 100,
        ..none
    };
    assert_eq!(simulate(duplicated, 1, 10).len(), 20);

    let reordered = Impairments {
        reorder: 100,
        ..none
    };
    let indexes: Vec<_> = simulate(reordered, 1, 4).iter().map(|d| d.index).collect();
    assert_eq!(indexes, [1, 0, 3, 2]);

    let corrupted = Impairments {
        corrupt: 100,
        ..none
    };
    assert!(
        simulate(corrupted, 1, 10)
            .iter()
            .all(|d| d.packet != [0; 32])
    );

    let delayed = Impairments {
        delay: Duration::from_millis(20),
        jitter: Duration::from_millis(10),
        ..none
    };
    let arrivals = simulate(delayed, 1, 100);
    let range = Duration::from_millis(20)..=Duration::from_millis(30);
    assert!(arrivals.iter().all(|d| range.contains(&d.delay)));
    assert!(arrivals.iter().any(|d| d.delay != arrivals[0].delay));
}

#[test]
fn handshake_survives_moderate_loss() {
    let lossy = Impairments {
        loss: 10,
        ..Default::default()
    };
    for seed in 0..25 {
        let mut link = Link::new(lossy, seed);
        for _ in 0..crate::transport::MAX_HANDSHAKE_ATTEMPTS {
            link.tick();
        }
        assert!(link.is_connected(), "seed {seed}");
    }
}

#[test]
fn handshake_survives_duplication_and_corruption() {
    let noisy = Impairments {
        duplicate: 50,
        corrupt: 10,
        ..Default::default()
    };
    for seed in 0..25 {
        let mut link = Link::new(noisy, seed);
        for _ in 0..crate::transport::MAX_HANDSHAKE_ATTEMPTS {
            link.tick();
        }
        assert!(link.is_connected(), "seed {seed}");
    }
}

#[test]
fn retry_connects_after_an_outage() {
    let outage = Impairments {
        loss: 100,
        ..Default::default()
    };
    let mut link = Link::new(outage, 1);
    for _ in 0..crate::transport::MAX_HANDSHAKE_ATTEMPTS {
        link.tick();
    }
    assert!(link.peers.iter().all(SecureTransport::gave_up));

    link.networks = [0, 1].map(|seed| Network::new(Impairments::default(), seed));
    link.peers[0].retry();
    link.tick();
    assert!(link.is_connected());
}

#[test]
fn only_surviving_packets_are_delivered() {
    let lossy = Impairments {
        loss: 25,
        burst: 5,
        burst_every: 40,
        ..Default::default()
    };
    let expected: Vec<u32> = simulate(lossy, 3, 200)
        .iter()
        .map(|d| d.index as u32)
        .collect();
    assert!(expected.len() < 200);
    assert_eq!(Link::connected(lossy, 3).stream(200), expected);
}

#[test]
fn duplicates_are_delivered_once() {
    let duplicating = Impairments {
        duplicate: 100,
        ..Default::default()
    };
    let accepted = Link::connected(duplicating, 1).stream(100);
    assert_eq!(accepted, (0..100).collect::<Vec<_>>());
}

#[test]
fn late_packets_are_dropped() {
    let reordering = Impairments {
        reorder: 100,
        ..Default::default()
    };
    let accepted = Link::connected(reordering, 1).stream(10);
    assert_eq!(accepted, [1, 3, 5, 7, 9]);
}

#[test]
fn corrupted_packets_are_dropped() {
    let corrupting = Impairments {
        corrupt: 30,
        ..Default::default()
    };
    let expected: Vec<u32> = simulate(corrupting, 5, 200)
        .iter()
        .filter(|d| !d.corrupted)
        .map(|d| d.index as u32)
        .collect();
    assert!(expected.len() < 200);
    assert_eq!(Link::connected(corrupting, 5).stream(200), expected);
}

#[test]
fn combined_impairments_keep_delivery_ordered_and_unique() {
    for seed in 0..10 {
        let accepted = Link::connected(combined(), seed).stream(200);
        assert!(accepted.len() > 100, "seed {seed}: {}", accepted.len());
        assert_once_in_order(&accepted);
    }
}
