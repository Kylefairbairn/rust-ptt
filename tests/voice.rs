use std::process::{Command, Output};

const KEY_ENV: &str = "RUST_PTT_KEY";

fn voice_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rust-ptt"));
    command
        .args(["127.0.0.1:0", "127.0.0.1:9", "--voice"])
        .env("RUST_LOG", "trace")
        .env("NO_COLOR", "1")
        .env_remove(KEY_ENV)
        // Point at an audio server that does not exist.
        .env("PULSE_SERVER", "unix:/nonexistent/rust-ptt-pulse")
        .env("PULSE_RUNTIME_PATH", "/nonexistent")
        .env("XDG_RUNTIME_DIR", "/nonexistent");
    command
}

fn failure_output(output: Output) -> String {
    assert!(!output.status.success());
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn refuses_to_start_without_a_key() {
    let output = failure_output(voice_command().output().unwrap());
    assert!(output.contains("RUST_PTT_KEY is not set"), "{output}");
}

#[test]
fn refuses_an_invalid_key_without_printing_it() {
    let key = "not-a-valid-key-1234";
    let output = failure_output(voice_command().env(KEY_ENV, key).output().unwrap());
    assert!(output.contains("RUST_PTT_KEY is invalid"), "{output}");
    assert!(!output.contains(key), "{output}");
}

// On Windows and macOS the audio devices cannot be hidden through the environment.
#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn reports_missing_audio_without_printing_the_key() {
    let key = "5c".repeat(32);
    let output = failure_output(voice_command().env(KEY_ENV, &key).output().unwrap());
    assert!(output.contains("cannot open audio devices"), "{output}");
    assert!(!output.contains(&key), "{output}");
}

#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn ctrl_c_exits_while_waiting_for_audio() {
    use std::os::unix::net::UnixListener;
    use std::process::Stdio;
    use std::thread;
    use std::time::{Duration, Instant};

    let path = std::env::temp_dir().join(format!("rust-ptt-{}.sock", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).unwrap();

    let mut child = voice_command()
        .env(KEY_ENV, "5c".repeat(32))
        .env("PULSE_SERVER", format!("unix:{}", path.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("peer should start");

    // Accept the connection and never answer, like a stalled audio server.
    let (_connection, _) = listener.accept().unwrap();
    let _ = std::fs::remove_file(&path);

    let status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill should be available on Unix");
    assert!(status.success());

    let deadline = Instant::now() + Duration::from_secs(3);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("peer did not exit after Ctrl+C");
        }
        thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("shutdown requested"), "{stdout}");
}
