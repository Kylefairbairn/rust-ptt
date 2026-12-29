#[cfg(unix)]
#[test]
fn ctrl_c_exits_without_waiting_for_stdin() {
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::{Duration, Instant};

    let mut child = Command::new(env!("CARGO_BIN_EXE_rust-ptt"))
        .args(["127.0.0.1:0", "127.0.0.1:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("peer should start");

    thread::sleep(Duration::from_millis(100));
    let signal_status = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill should be available on Unix");
    assert!(signal_status.success());

    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(status) = child.try_wait().expect("child status should be readable") {
            assert!(status.success());
            return;
        }
        assert!(Instant::now() < deadline, "peer did not exit after Ctrl+C");
        thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
#[test]
fn stdin_read_errors_are_reported() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new(env!("CARGO_BIN_EXE_rust-ptt"))
        .args(["127.0.0.1:0", "127.0.0.1:1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("peer should start");

    child
        .stdin
        .take()
        .expect("stdin should be available")
        .write_all(&[0xff, b'\n'])
        .expect("invalid input should be written");

    let output = child.wait_with_output().expect("peer should exit");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("error:"));
}
