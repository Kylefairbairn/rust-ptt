mod audio;
mod codec;
#[cfg(test)]
mod impairment;
mod ptt;
mod session;
mod transport;

use std::env;
use std::io;
use std::io::BufRead;

use ptt::{PttEvent, PushToTalk};
use tokio::net::UdpSocket;
use tracing::{info, warn};

const MAX_MESSAGE_BYTES: usize = 1_024;

const HELP: &str = "\
rust-ptt: push-to-talk between two peers over UDP

Usage: rust-ptt <local_addr> <peer_addr> [--ptt|--voice]
       rust-ptt --help | --version

Modes:
  (none)    Unencrypted text messages
  --ptt     Unencrypted text messages, sent only while transmitting
  --voice   Encrypted Opus voice; requires RUST_PTT_KEY (64 hex characters)

Commands in --ptt and --voice modes:
  /press    Start transmitting
  /release  Stop transmitting

Example:
  rust-ptt 0.0.0.0:7000 192.168.1.20:7000 --voice

Press Ctrl+C to quit. Set RUST_LOG=debug for more logging.";

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

async fn run() -> io::Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,pulseaudio=off"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let args: Vec<String> = env::args().collect();
    if let [_, flag] = args.as_slice() {
        match flag.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--version" | "-V" => {
                println!("rust-ptt {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => {}
        }
    }
    if let [_, local_addr, peer_addr, flag] = args.as_slice()
        && flag == "--voice"
    {
        return run_voice(local_addr, peer_addr).await;
    }
    let (local_addr, peer_addr, ptt_enabled) = parse_args(&args)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;

    let socket = UdpSocket::bind(local_addr).await?;
    info!(local = %local_addr, peer = %peer_addr, "peer started");
    let ptt = ptt_enabled.then(PushToTalk::default);
    if let Some(ptt) = &ptt {
        info!(state = ?ptt.state(), "push-to-talk enabled");
    }
    run_peer(socket, peer_addr, ptt).await
}

async fn run_voice(local_addr: &str, peer_addr: &str) -> io::Result<()> {
    let key = transport::PreSharedKey::from_env()?;
    let socket = UdpSocket::bind(local_addr).await?;
    let is_ipv4 = socket.local_addr()?.is_ipv4();
    let peer = tokio::net::lookup_host(peer_addr)
        .await?
        .find(|addr| addr.is_ipv4() == is_ipv4)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("no usable address for peer {peer_addr}"),
            )
        })?;
    info!(local = %local_addr, peer = %peer_addr, "peer started");

    let shutdown = tokio::signal::ctrl_c();
    tokio::pin!(shutdown);
    let audio = tokio::select! {
        // Install the Ctrl+C handler before opening audio devices.
        biased;
        result = &mut shutdown => {
            result?;
            info!("shutdown requested");
            return Ok(());
        }
        audio = audio::DefaultAudio::open() => audio?,
    };
    let transport = transport::SecureTransport::new(key);
    session::run(
        socket,
        peer,
        audio,
        transport,
        spawn_stdin_reader(),
        shutdown,
    )
    .await
}

fn parse_args(args: &[String]) -> Result<(&str, &str, bool), String> {
    let ptt_enabled = match args {
        [_, _, _] => false,
        [_, _, _, flag] if flag == "--ptt" => true,
        _ => {
            return Err(format!(
                "usage: {} <local_addr> <peer_addr> [--ptt|--voice]",
                args[0]
            ));
        }
    };
    Ok((&args[1], &args[2], ptt_enabled))
}

fn parse_ptt_command(line: &str) -> Option<PttEvent> {
    match line {
        "/press" => Some(PttEvent::Press),
        "/release" => Some(PttEvent::Release),
        _ => None,
    }
}

/// Handles one line of local input. Without push-to-talk, every line is a message.
async fn handle_input(
    socket: &UdpSocket,
    peer_addr: &str,
    ptt: Option<&mut PushToTalk>,
    line: &str,
) {
    if let Some(ptt) = ptt {
        if let Some(event) = parse_ptt_command(line) {
            match ptt.handle(event) {
                Ok(state) => info!(?event, ?state, "push-to-talk state changed"),
                Err(reason) => {
                    warn!(?event, state = ?ptt.state(), %reason, "ignored push-to-talk command");
                }
            }
            return;
        }
        if !ptt.can_send() {
            warn!(state = ?ptt.state(), "message was not sent: use /press to transmit");
            return;
        }
    }

    if let Err(error) = send_message(socket, peer_addr, line).await {
        warn!(%error, "message was not sent");
    }
}

fn spawn_stdin_reader() -> tokio::sync::mpsc::Receiver<io::Result<String>> {
    let (sender, receiver) = tokio::sync::mpsc::channel(16);
    std::thread::spawn(move || {
        let stdin = io::stdin();
        let mut stdin = stdin.lock();
        let mut line = String::new();

        loop {
            line.clear();
            match stdin.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let line = line.trim_end_matches(['\r', '\n']).to_owned();
                    if sender.blocking_send(Ok(line)).is_err() {
                        break;
                    }
                }
                Err(error) => {
                    let _ = sender.blocking_send(Err(error));
                    break;
                }
            }
        }
    });
    receiver
}

async fn run_peer(
    socket: UdpSocket,
    peer_addr: &str,
    mut ptt: Option<PushToTalk>,
) -> io::Result<()> {
    let mut input = spawn_stdin_reader();
    let mut receive_buffer = [0_u8; MAX_MESSAGE_BYTES + 1];
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);

    loop {
        tokio::select! {
            line = input.recv() => {
                match line {
                    Some(Ok(line)) => {
                        handle_input(&socket, peer_addr, ptt.as_mut(), &line).await;
                    }
                    Some(Err(error)) => {
                        warn!(%error, "standard input read failed");
                        return Err(error);
                    }
                    None => {
                        info!("standard input closed");
                        return Ok(());
                    }
                }
            }
            result = socket.recv_from(&mut receive_buffer) => {
                let (length, sender) = match result {
                    Ok(received) => received,
                    Err(error) if is_transient_udp_error(&error) => continue,
                    Err(error) => return Err(error),
                };
                match decode_datagram(&receive_buffer[..length]) {
                    Ok(message) => println!("{sender}: {message}"),
                    Err(reason) => warn!(%sender, %reason, "ignored datagram"),
                }
            }
            result = &mut ctrl_c => {
                result?;
                info!("shutdown requested");
                return Ok(());
            }
        }
    }
}

/// Windows reports some harmless UDP conditions as receive errors: an earlier
/// datagram that reached a closed port, or one too large for the buffer.
fn is_transient_udp_error(error: &io::Error) -> bool {
    const WSAEMSGSIZE: i32 = 10040;
    cfg!(windows)
        && (error.kind() == io::ErrorKind::ConnectionReset
            || error.raw_os_error() == Some(WSAEMSGSIZE))
}

async fn send_message(socket: &UdpSocket, peer_addr: &str, message: &str) -> io::Result<()> {
    validate_message(message)
        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;

    socket.send_to(message.as_bytes(), peer_addr).await?;
    info!(peer = %peer_addr, bytes = message.len(), "message sent");
    Ok(())
}

fn validate_message(message: &str) -> Result<(), &'static str> {
    if message.is_empty() {
        return Err("message must not be empty");
    }
    if message.len() > MAX_MESSAGE_BYTES {
        return Err("message is too large (maximum is 1024 bytes)");
    }
    Ok(())
}

fn decode_datagram(bytes: &[u8]) -> Result<&str, &'static str> {
    if bytes.is_empty() {
        return Err("message must not be empty");
    }
    if bytes.len() > MAX_MESSAGE_BYTES {
        return Err("message is too large (maximum is 1024 bytes)");
    }
    std::str::from_utf8(bytes).map_err(|_| "message is not valid UTF-8")
}

#[cfg(test)]
mod tests {
    use super::{MAX_MESSAGE_BYTES, decode_datagram, parse_args, send_message, validate_message};
    use tokio::net::UdpSocket;

    #[test]
    fn rejects_empty_messages() {
        assert!(validate_message("").is_err());
    }

    #[test]
    fn accepts_message_at_size_limit() {
        assert!(validate_message(&"x".repeat(MAX_MESSAGE_BYTES)).is_ok());
    }

    #[test]
    fn rejects_messages_over_size_limit() {
        assert!(validate_message(&"x".repeat(MAX_MESSAGE_BYTES + 1)).is_err());
    }

    #[test]
    fn rejects_invalid_arguments() {
        let args = vec!["rust-ptt".to_owned()];
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn parses_optional_ptt_flag() {
        let mut args = ["rust-ptt", "127.0.0.1:7000", "127.0.0.1:7001"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(
            parse_args(&args),
            Ok(("127.0.0.1:7000", "127.0.0.1:7001", false))
        );
        args.push("--ptt".to_owned());
        assert_eq!(
            parse_args(&args),
            Ok(("127.0.0.1:7000", "127.0.0.1:7001", true))
        );
        args[3] = "--other".to_owned();
        assert!(parse_args(&args).is_err());
    }

    #[test]
    fn rejects_invalid_datagrams() {
        assert!(decode_datagram(&[]).is_err());
        assert!(decode_datagram(&[0xff]).is_err());
        assert!(decode_datagram(&vec![b'x'; MAX_MESSAGE_BYTES + 1]).is_err());
    }

    #[tokio::test]
    async fn sends_and_receives_a_udp_message() {
        let receiver = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let sender = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let receiver_addr = receiver.local_addr().unwrap();

        send_message(&sender, &receiver_addr.to_string(), "hello")
            .await
            .unwrap();

        let mut buffer = [0_u8; MAX_MESSAGE_BYTES + 1];
        let (length, sender_addr) = receiver.recv_from(&mut buffer).await.unwrap();
        assert_eq!(sender_addr, sender.local_addr().unwrap());
        assert_eq!(&buffer[..length], b"hello");
    }
}
