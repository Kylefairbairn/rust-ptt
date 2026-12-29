//! Authenticated, encrypted transport for voice packets.
//!
//! Uses the Noise protocol through the `snow` crate. This module only builds
//! and parses datagrams; the caller moves them over UDP.

use std::env::{self, VarError};
use std::fmt;
use std::io;

use snow::{Builder, HandshakeState, StatelessTransportState};

use crate::codec::MAX_ENCODED_BYTES;

pub const KEY_ENV: &str = "RUST_PTT_KEY";
/// Handshake attempts made before waiting for the peer or for user input.
pub const MAX_HANDSHAKE_ATTEMPTS: u32 = 10;

const NOISE_PARAMS: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
const PROLOGUE: &[u8] = b"rust-ptt voice v1";

const INIT: u8 = 1;
const RESPONSE: u8 = 2;
const DATA: u8 = 3;

const KEY_BYTES: usize = 32;
const TAG_BYTES: usize = 16;
/// Type byte, 32-byte ephemeral public key, and authentication tag.
const HANDSHAKE_BYTES: usize = 1 + 32 + TAG_BYTES;
/// Type byte and 8-byte packet counter.
const DATA_HEADER_BYTES: usize = 1 + 8;
const MAX_PAYLOAD_BYTES: usize = MAX_ENCODED_BYTES;
pub const MAX_PACKET_BYTES: usize = DATA_HEADER_BYTES + MAX_PAYLOAD_BYTES + TAG_BYTES;

/// A 256-bit pre-shared key. Its contents are never formatted.
pub struct PreSharedKey([u8; KEY_BYTES]);

impl fmt::Debug for PreSharedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PreSharedKey(redacted)")
    }
}

impl PreSharedKey {
    pub fn from_env() -> io::Result<Self> {
        Self::from_var(env::var(KEY_ENV))
    }

    fn from_var(value: Result<String, VarError>) -> io::Result<Self> {
        // `VarError` can contain the value, so it is never included.
        let text = match value {
            Ok(text) => text,
            Err(VarError::NotPresent) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("{KEY_ENV} is not set: voice mode needs a pre-shared key"),
                ));
            }
            Err(VarError::NotUnicode(_)) => String::new(),
        };
        Self::parse(&text).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{KEY_ENV} is invalid: expected 64 hexadecimal characters"),
            )
        })
    }

    fn parse(text: &str) -> Option<Self> {
        let digits = text.as_bytes();
        if digits.len() != KEY_BYTES * 2 {
            return None;
        }
        let nibble = |digit: u8| char::from(digit).to_digit(16).map(|value| value as u8);
        let mut key = [0_u8; KEY_BYTES];
        for (byte, pair) in key.iter_mut().zip(digits.as_chunks::<2>().0) {
            *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
        }
        Some(Self(key))
    }
}

/// What an accepted datagram produced.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Received {
    /// A datagram to send back to the peer.
    pub reply: Option<Vec<u8>>,
    /// A decrypted voice payload.
    pub payload: Option<Vec<u8>>,
}

/// One established set of keys and its packet counters.
struct Session {
    cipher: StatelessTransportState,
    /// The handshake request that created this session.
    init: Vec<u8>,
    next_send: u64,
    next_receive: u64,
}

impl Session {
    fn new(handshake: HandshakeState, init: Vec<u8>) -> Result<Self, &'static str> {
        let cipher = handshake
            .into_stateless_transport_mode()
            .map_err(|_| "cannot finish handshake")?;
        Ok(Self {
            cipher,
            init,
            next_send: 0,
            next_receive: 0,
        })
    }

    fn encrypt(&mut self, payload: &[u8]) -> Result<Vec<u8>, &'static str> {
        if payload.len() > MAX_PAYLOAD_BYTES {
            return Err("payload is too large");
        }
        let nonce = self.next_send;
        // Advance first so a nonce is never used twice.
        self.next_send = nonce.checked_add(1).ok_or("packet counter exhausted")?;

        let mut packet = vec![0_u8; DATA_HEADER_BYTES + payload.len() + TAG_BYTES];
        packet[0] = DATA;
        packet[1..DATA_HEADER_BYTES].copy_from_slice(&nonce.to_be_bytes());
        let (header, body) = packet.split_at_mut(DATA_HEADER_BYTES);
        self.cipher
            .write_message_with_additional_data(nonce, header, payload, body)
            .map_err(|_| "encryption failed")?;
        Ok(packet)
    }

    fn decrypt(&mut self, packet: &[u8]) -> Result<Vec<u8>, &'static str> {
        let (header, body) = packet.split_at(DATA_HEADER_BYTES);
        let nonce = u64::from_be_bytes(header[1..].try_into().unwrap());
        if nonce < self.next_receive {
            return Err("replayed or out-of-order packet");
        }
        let next = nonce.checked_add(1).ok_or("packet counter exhausted")?;

        let mut payload = vec![0_u8; body.len() - TAG_BYTES];
        self.cipher
            .read_message_with_additional_data(nonce, header, body, &mut payload)
            .map_err(|_| "packet authentication failed")?;
        // Only an authenticated packet may advance the counter.
        self.next_receive = next;
        Ok(payload)
    }
}

/// A handshake this peer started.
struct Outgoing {
    handshake: HandshakeState,
    init: Vec<u8>,
}

/// A handshake the peer started, held until the peer proves it is live.
struct Incoming {
    session: Session,
    response: Vec<u8>,
}

pub struct SecureTransport {
    key: PreSharedKey,
    active: Option<Session>,
    outgoing: Option<Outgoing>,
    incoming: Option<Incoming>,
    attempts_left: u32,
}

impl SecureTransport {
    pub fn new(key: PreSharedKey) -> Self {
        Self {
            key,
            active: None,
            outgoing: None,
            incoming: None,
            attempts_left: MAX_HANDSHAKE_ATTEMPTS,
        }
    }

    pub fn is_established(&self) -> bool {
        self.active.is_some()
    }

    /// True when no session exists and the current round of attempts is over.
    pub fn gave_up(&self) -> bool {
        self.active.is_none() && self.attempts_left == 0
    }

    /// Allows another bounded round of attempts after an earlier round failed.
    pub fn retry(&mut self) {
        if self.gave_up() {
            self.outgoing = None;
            self.attempts_left = MAX_HANDSHAKE_ATTEMPTS;
        }
    }

    fn builder(&self) -> Result<Builder<'_>, &'static str> {
        let params = NOISE_PARAMS
            .parse()
            .map_err(|_| "invalid Noise parameters")?;
        Builder::new(params)
            .psk(0, &self.key.0)
            .and_then(|builder| builder.prologue(PROLOGUE))
            .map_err(|_| "cannot set up handshake")
    }

    /// Returns the next handshake datagram, if one is due. Call periodically.
    pub fn poll(&mut self) -> Result<Option<Vec<u8>>, &'static str> {
        if self.attempts_left == 0 {
            return Ok(None);
        }

        if let Some(session) = &mut self.active {
            // Keep confirming until the peer answers on this session.
            if session.cipher.is_initiator() && session.next_receive == 0 {
                self.attempts_left -= 1;
                return session.encrypt(&[]).map(Some);
            }
            return Ok(None);
        }

        self.attempts_left -= 1;
        if self.incoming.is_some() {
            // The peer is connecting to us; give it time to confirm.
            if self.attempts_left == 0 {
                self.incoming = None;
            }
            return Ok(None);
        }

        if let Some(outgoing) = &self.outgoing {
            return Ok(Some(outgoing.init.clone()));
        }
        let mut handshake = self
            .builder()?
            .build_initiator()
            .map_err(|_| "cannot set up handshake")?;
        let init = write_handshake(&mut handshake, INIT)?;
        self.outgoing = Some(Outgoing {
            handshake,
            init: init.clone(),
        });
        Ok(Some(init))
    }

    pub fn encrypt(&mut self, payload: &[u8]) -> Result<Vec<u8>, &'static str> {
        if payload.is_empty() {
            return Err("payload is empty");
        }
        self.active
            .as_mut()
            .ok_or("secure session is not established")?
            .encrypt(payload)
    }

    /// Processes one datagram. An error means the datagram should be dropped.
    pub fn receive(&mut self, packet: &[u8]) -> Result<Received, &'static str> {
        if packet.len() > MAX_PACKET_BYTES {
            return Err("packet is too large");
        }
        match packet.first() {
            Some(&INIT) if packet.len() == HANDSHAKE_BYTES => self.receive_init(packet),
            Some(&RESPONSE) if packet.len() == HANDSHAKE_BYTES => self.receive_response(packet),
            Some(&DATA) if packet.len() >= DATA_HEADER_BYTES + TAG_BYTES => {
                self.receive_data(packet)
            }
            _ => Err("malformed or unencrypted packet"),
        }
    }

    fn receive_init(&mut self, packet: &[u8]) -> Result<Received, &'static str> {
        if self.active.as_ref().is_some_and(|s| s.init == packet) {
            return Err("replayed handshake");
        }
        if let Some(incoming) = &self.incoming
            && incoming.session.init == packet
        {
            // Our response may have been lost, so repeat it.
            return Ok(reply(incoming.response.clone()));
        }

        let mut handshake = self
            .builder()?
            .build_responder()
            .map_err(|_| "cannot set up handshake")?;
        read_handshake(&mut handshake, packet)?;

        // When both peers start at once, the smaller request wins.
        // An abandoned request always yields.
        if !self.gave_up()
            && let Some(outgoing) = &self.outgoing
            && outgoing.init.as_slice() <= packet
        {
            return Ok(Received::default());
        }

        let response = write_handshake(&mut handshake, RESPONSE)?;
        self.incoming = Some(Incoming {
            session: Session::new(handshake, packet.to_vec())?,
            response: response.clone(),
        });
        self.outgoing = None;
        Ok(reply(response))
    }

    fn receive_response(&mut self, packet: &[u8]) -> Result<Received, &'static str> {
        let outgoing = self
            .outgoing
            .as_mut()
            .ok_or("unexpected handshake response")?;
        // `snow` restores its state when reading fails.
        read_handshake(&mut outgoing.handshake, packet)?;
        let outgoing = self
            .outgoing
            .take()
            .ok_or("unexpected handshake response")?;

        let mut session = Session::new(outgoing.handshake, outgoing.init)?;
        let confirmation = session.encrypt(&[])?;
        self.active = Some(session);
        self.incoming = None;
        self.attempts_left = MAX_HANDSHAKE_ATTEMPTS;
        Ok(reply(confirmation))
    }

    fn decrypt_active(&mut self, packet: &[u8]) -> Result<Vec<u8>, &'static str> {
        self.active
            .as_mut()
            .ok_or("secure session is not established")?
            .decrypt(packet)
    }

    fn receive_data(&mut self, packet: &[u8]) -> Result<Received, &'static str> {
        let payload = match self.decrypt_active(packet) {
            Ok(payload) => payload,
            Err(reason) => {
                // A new session replaces the old one only after the peer
                // sends a valid packet on it, so a replayed request cannot
                // break a working session.
                let incoming = self.incoming.as_mut().ok_or(reason)?;
                let payload = incoming.session.decrypt(packet).map_err(|_| reason)?;
                self.active = self.incoming.take().map(|incoming| incoming.session);
                payload
            }
        };

        if !payload.is_empty() {
            return Ok(Received {
                reply: None,
                payload: Some(payload),
            });
        }
        // An empty payload confirms the session. The responder answers it.
        let session = self
            .active
            .as_mut()
            .ok_or("secure session is not established")?;
        if session.cipher.is_initiator() {
            Ok(Received::default())
        } else {
            session.encrypt(&[]).map(reply)
        }
    }
}

fn reply(packet: Vec<u8>) -> Received {
    Received {
        reply: Some(packet),
        payload: None,
    }
}

fn write_handshake(handshake: &mut HandshakeState, kind: u8) -> Result<Vec<u8>, &'static str> {
    let mut packet = vec![0_u8; HANDSHAKE_BYTES];
    packet[0] = kind;
    let length = handshake
        .write_message(&[], &mut packet[1..])
        .map_err(|_| "cannot write handshake")?;
    if length != HANDSHAKE_BYTES - 1 {
        return Err("unexpected handshake length");
    }
    Ok(packet)
}

fn read_handshake(handshake: &mut HandshakeState, packet: &[u8]) -> Result<(), &'static str> {
    let mut payload = [0_u8; HANDSHAKE_BYTES];
    handshake
        .read_message(&packet[1..], &mut payload)
        .map(|_| ())
        .map_err(|_| "handshake authentication failed")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn test_key(byte: u8) -> PreSharedKey {
        PreSharedKey([byte; KEY_BYTES])
    }

    /// Delivers datagrams back and forth until neither side has more to say.
    fn exchange(from: &mut SecureTransport, to: &mut SecureTransport, packet: Vec<u8>) {
        if let Some(answer) = to.receive(&packet).unwrap().reply {
            exchange(to, from, answer);
        }
    }

    fn connect(a: &mut SecureTransport, b: &mut SecureTransport) {
        let init = a.poll().unwrap().unwrap();
        exchange(a, b, init);
        assert!(a.is_established() && b.is_established());
    }

    fn connected_pair() -> (SecureTransport, SecureTransport) {
        let mut a = SecureTransport::new(test_key(1));
        let mut b = SecureTransport::new(test_key(1));
        connect(&mut a, &mut b);
        (a, b)
    }

    #[test]
    fn parses_valid_keys() {
        let key = PreSharedKey::from_var(Ok("aB".repeat(32))).unwrap();
        assert_eq!(key.0, [0xab; 32]);
        assert_eq!(format!("{key:?}"), "PreSharedKey(redacted)");
    }

    #[test]
    fn rejects_missing_and_invalid_keys_without_revealing_them() {
        assert!(PreSharedKey::from_var(Err(VarError::NotPresent)).is_err());
        let secret = "secret-value";
        let invalid = [
            String::new(),
            secret.to_owned(),
            "a".repeat(63),
            "a".repeat(66),
            "+a".repeat(32),
            "é".repeat(32),
            format!("{secret}{}", "a".repeat(52)),
        ];
        for value in invalid {
            let error = PreSharedKey::from_var(Ok(value.clone())).unwrap_err();
            assert!(!error.to_string().contains(secret));
            assert!(error.to_string().contains("invalid"));
        }
        let error = PreSharedKey::from_var(Err(VarError::NotUnicode(secret.into()))).unwrap_err();
        assert!(!error.to_string().contains(secret));
    }

    #[test]
    fn peers_with_the_same_key_exchange_encrypted_payloads() {
        let (mut a, mut b) = connected_pair();
        let payload = b"recognizable voice payload";

        let packet = a.encrypt(payload).unwrap();
        assert!(!packet.windows(payload.len()).any(|w| w == payload));
        assert_eq!(b.receive(&packet).unwrap().payload.unwrap(), payload);

        let packet = b.encrypt(payload).unwrap();
        assert_eq!(a.receive(&packet).unwrap().payload.unwrap(), payload);
    }

    #[test]
    fn peers_with_different_keys_cannot_connect() {
        let mut a = SecureTransport::new(test_key(1));
        let mut b = SecureTransport::new(test_key(2));
        let init = a.poll().unwrap().unwrap();
        assert!(b.receive(&init).is_err());
        assert!(!a.is_established() && !b.is_established());
        assert!(a.encrypt(b"voice").is_err());
    }

    #[test]
    fn drops_tampered_packets() {
        let (mut a, mut b) = connected_pair();
        let packet = a.encrypt(b"voice").unwrap();
        for index in 0..packet.len() {
            let mut tampered = packet.clone();
            tampered[index] ^= 0x40;
            assert!(b.receive(&tampered).is_err(), "byte {index}");
        }
        // Tampered counters must not block the genuine packet.
        assert!(b.receive(&packet).is_ok());
    }

    #[test]
    fn drops_tampered_handshakes() {
        let mut a = SecureTransport::new(test_key(1));
        let mut b = SecureTransport::new(test_key(1));
        let init = a.poll().unwrap().unwrap();
        let mut tampered = init.clone();
        tampered[HANDSHAKE_BYTES - 1] ^= 1;
        assert!(b.receive(&tampered).is_err());

        let response = b.receive(&init).unwrap().reply.unwrap();
        let mut tampered = response.clone();
        tampered[5] ^= 1;
        assert!(a.receive(&tampered).is_err());
        exchange(&mut b, &mut a, response);
        assert!(b.is_established());
    }

    #[test]
    fn drops_replayed_packets() {
        let (mut a, mut b) = connected_pair();
        let first = a.encrypt(b"one").unwrap();
        let second = a.encrypt(b"two").unwrap();
        b.receive(&first).unwrap();
        assert!(b.receive(&first).is_err());
        b.receive(&second).unwrap();
        assert!(b.receive(&second).is_err());
        assert!(b.receive(&first).is_err());
    }

    #[test]
    fn replayed_handshakes_do_not_disturb_a_session() {
        let mut a = SecureTransport::new(test_key(1));
        let mut b = SecureTransport::new(test_key(1));
        let old_init = a.poll().unwrap().unwrap();
        let old_response = b.receive(&old_init).unwrap().reply.unwrap();
        let old_confirmation = a.receive(&old_response).unwrap().reply.unwrap();
        exchange(&mut a, &mut b, old_confirmation.clone());

        assert!(b.receive(&old_init).is_err());
        assert!(a.receive(&old_response).is_err());

        let mut restarted = SecureTransport::new(test_key(1));
        connect(&mut restarted, &mut b);

        // An older request is answered but never replaces the session.
        b.receive(&old_init).unwrap();
        assert!(b.receive(&old_confirmation).is_err());
        let packet = restarted.encrypt(b"still here").unwrap();
        assert_eq!(b.receive(&packet).unwrap().payload.unwrap(), b"still here");
    }

    #[test]
    fn drops_unencrypted_and_malformed_packets() {
        let (_, mut b) = connected_pair();
        for packet in [&b""[..], b"hello", &[DATA; 3], &[INIT; 10], &[DATA; 40]] {
            assert!(b.receive(packet).is_err());
        }
    }

    #[test]
    fn bounds_packet_sizes() {
        let (mut a, mut b) = connected_pair();
        let packet = a.encrypt(&[7; MAX_PAYLOAD_BYTES]).unwrap();
        assert_eq!(packet.len(), MAX_PACKET_BYTES);
        assert!(b.receive(&packet).is_ok());
        assert!(a.encrypt(&[7; MAX_PAYLOAD_BYTES + 1]).is_err());
        assert!(b.receive(&[DATA; MAX_PACKET_BYTES + 1]).is_err());
    }

    #[test]
    fn bounds_handshake_attempts() {
        let mut a = SecureTransport::new(test_key(1));
        for _ in 0..MAX_HANDSHAKE_ATTEMPTS {
            assert!(a.poll().unwrap().is_some());
        }
        assert!(a.gave_up());
        assert_eq!(a.poll().unwrap(), None);

        a.retry();
        assert!(a.poll().unwrap().is_some());
    }

    #[test]
    fn accepts_a_peer_that_starts_after_attempts_ran_out() {
        let mut a = SecureTransport::new(test_key(1));
        while a.poll().unwrap().is_some() {}
        assert!(a.gave_up());
        let mut b = SecureTransport::new(test_key(1));
        connect(&mut b, &mut a);
    }

    #[test]
    fn resolves_simultaneous_handshakes() {
        let mut a = SecureTransport::new(test_key(1));
        let mut b = SecureTransport::new(test_key(1));
        let from_a = a.poll().unwrap().unwrap();
        let from_b = b.poll().unwrap().unwrap();
        let at_b = b.receive(&from_a).unwrap().reply;
        let at_a = a.receive(&from_b).unwrap().reply;
        match (at_b, at_a) {
            (Some(response), None) => exchange(&mut b, &mut a, response),
            (None, Some(response)) => exchange(&mut a, &mut b, response),
            other => panic!("expected exactly one winner: {other:?}"),
        }
        assert!(a.is_established() && b.is_established());
    }

    #[test]
    fn recovers_from_lost_handshake_packets() {
        let mut a = SecureTransport::new(test_key(1));
        let mut b = SecureTransport::new(test_key(1));
        let init = a.poll().unwrap().unwrap();
        b.receive(&init).unwrap(); // Response lost.

        let init = a.poll().unwrap().unwrap();
        let response = b.receive(&init).unwrap().reply.unwrap();
        a.receive(&response).unwrap(); // Confirmation lost.
        assert!(!b.is_established());

        let confirmation = a.poll().unwrap().unwrap();
        exchange(&mut a, &mut b, confirmation);
        assert!(b.is_established());
        assert_eq!(a.poll().unwrap(), None);
    }
}
