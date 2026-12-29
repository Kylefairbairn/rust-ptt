use std::io::{BufRead, BufReader, Write};
use std::net::UdpSocket;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(5);

struct Peer {
    child: Child,
    stdin: Option<ChildStdin>,
    output: Receiver<String>,
    addr: String,
    remote: UdpSocket,
}

impl Peer {
    fn start(extra_args: &[&str]) -> Self {
        let remote = UdpSocket::bind("127.0.0.1:0").unwrap();
        remote.set_read_timeout(Some(TIMEOUT)).unwrap();
        // Pick a free port for the peer by binding and releasing it.
        let addr = UdpSocket::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .to_string();

        let mut child = Command::new(env!("CARGO_BIN_EXE_rust-ptt"))
            .args([addr.as_str(), &remote.local_addr().unwrap().to_string()])
            .args(extra_args)
            .env("RUST_LOG", "info")
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("peer should start");

        let stdin = child.stdin.take();
        let stdout = child.stdout.take().unwrap();
        let (sender, output) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });

        let peer = Self {
            child,
            stdin,
            output,
            addr,
            remote,
        };
        peer.wait_for("peer started");
        peer
    }

    fn send(&mut self, line: &str) {
        writeln!(self.stdin.as_mut().unwrap(), "{line}").unwrap();
    }

    fn wait_for(&self, expected: &str) -> String {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let line = self
                .output
                .recv_timeout(remaining)
                .unwrap_or_else(|_| panic!("peer did not print {expected:?}"));
            if line.contains(expected) {
                return line;
            }
        }
    }

    fn received_by_remote(&self) -> String {
        let mut buffer = [0_u8; 2048];
        let (length, _) = self
            .remote
            .recv_from(&mut buffer)
            .expect("remote should receive a datagram");
        String::from_utf8(buffer[..length].to_vec()).unwrap()
    }

    fn send_from_remote(&self, message: &str) {
        self.remote.send_to(message.as_bytes(), &self.addr).unwrap();
    }

    fn wait_for_exit(&mut self) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "peer exited with {status}");
                return;
            }
            assert!(Instant::now() < deadline, "peer did not exit");
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn press(&mut self) {
        self.send("/press");
        let line = self.wait_for("push-to-talk state changed");
        assert!(line.contains("Transmitting"), "{line}");
    }

    fn release(&mut self) {
        self.send("/release");
        let line = self.wait_for("push-to-talk state changed");
        assert!(line.contains("Idle"), "{line}");
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn sends_only_while_transmitting() {
    let mut peer = Peer::start(&["--ptt"]);
    assert!(peer.wait_for("push-to-talk enabled").contains("Idle"));

    peer.send("before press");
    peer.wait_for("message was not sent");

    peer.press();
    peer.send("while pressed");
    assert_eq!(peer.received_by_remote(), "while pressed");

    peer.release();
    peer.send("after release");
    peer.wait_for("message was not sent");

    // The next datagram must be the new message, so nothing blocked was sent.
    peer.press();
    peer.send("pressed again");
    assert_eq!(peer.received_by_remote(), "pressed again");

    drop(peer.stdin.take());
    peer.wait_for_exit();
}

#[test]
fn repeated_commands_are_ignored() {
    let mut peer = Peer::start(&["--ptt"]);

    peer.send("/release");
    peer.wait_for("already idle");

    peer.press();
    peer.send("/press");
    peer.wait_for("already transmitting");

    peer.send("still transmitting");
    assert_eq!(peer.received_by_remote(), "still transmitting");
}

#[test]
fn receives_in_both_states() {
    let mut peer = Peer::start(&["--ptt"]);

    peer.send_from_remote("while idle");
    peer.wait_for(": while idle");

    peer.press();
    peer.send_from_remote("while transmitting");
    peer.wait_for(": while transmitting");
}

#[test]
fn commands_are_plain_text_without_ptt_flag() {
    let mut peer = Peer::start(&[]);

    peer.send("/press");
    assert_eq!(peer.received_by_remote(), "/press");
}

#[cfg(unix)]
#[test]
fn ctrl_c_exits_in_both_states() {
    for transmitting in [false, true] {
        let mut peer = Peer::start(&["--ptt"]);
        if transmitting {
            peer.press();
        } else {
            // A handled command shows that the event loop is running.
            peer.send("/release");
            peer.wait_for("already idle");
        }

        let status = Command::new("kill")
            .args(["-INT", &peer.child.id().to_string()])
            .status()
            .expect("kill should be available on Unix");
        assert!(status.success());

        peer.wait_for("shutdown requested");
        peer.wait_for_exit();
    }
}
