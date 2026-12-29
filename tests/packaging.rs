use std::process::Command;

fn run(flag: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_rust-ptt"))
        .arg(flag)
        .output()
        .unwrap();
    assert!(output.status.success(), "{flag} failed");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn help_describes_modes() {
    for flag in ["--help", "-h"] {
        let help = run(flag);
        for expected in ["Usage:", "--ptt", "--voice", "RUST_PTT_KEY", "/press"] {
            assert!(help.contains(expected), "{help}");
        }
    }
}

#[test]
fn version_matches_manifest() {
    for flag in ["--version", "-V"] {
        assert_eq!(
            run(flag).trim(),
            concat!("rust-ptt ", env!("CARGO_PKG_VERSION"))
        );
    }
}

/// Runs the packaging script in a scratch copy of the project, with a stand-in
/// for `cargo` that reuses the test binary.
#[cfg(unix)]
#[test]
fn package_contains_only_binary_and_docs() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scratch = std::env::temp_dir().join(format!("rust-ptt-pkg-{}", std::process::id()));
    let _ = fs::remove_dir_all(&scratch);
    for dir in ["scripts", "docs", "bin"] {
        fs::create_dir_all(scratch.join(dir)).unwrap();
    }
    for file in [
        "Cargo.toml",
        "README.md",
        "docs/DEPLOYMENT.md",
        "scripts/package.sh",
        "LICENSE",
        "CHANGELOG.md",
    ] {
        fs::copy(root.join(file), scratch.join(file)).unwrap();
    }
    fs::write(scratch.join("secret.key"), "5c".repeat(32)).unwrap();
    fs::write(scratch.join("docs/secret.key"), "5c".repeat(32)).unwrap();

    let cargo = scratch.join("bin/cargo");
    fs::write(
        &cargo,
        "#!/bin/sh\nmkdir -p target/test-target/release\n\
         cp \"$TEST_BINARY\" target/test-target/release/rust-ptt\n",
    )
    .unwrap();
    fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();

    let path = format!(
        "{}:{}",
        scratch.join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    let output = Command::new("sh")
        .args(["scripts/package.sh", "test-target"])
        .current_dir(&scratch)
        .env("PATH", path)
        .env("TEST_BINARY", env!("CARGO_BIN_EXE_rust-ptt"))
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("PACKAGE_OUT_DIR")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let name = concat!("rust-ptt-", env!("CARGO_PKG_VERSION"), "-test-target");
    let archive = format!("{name}.tar.gz");
    let dist = scratch.join("dist");
    let sh = |script: &str| {
        let output = Command::new("sh")
            .args(["-c", script])
            .current_dir(&dist)
            .output()
            .unwrap();
        assert!(output.status.success(), "{script} failed");
        String::from_utf8(output.stdout).unwrap()
    };

    sh(&format!(
        "(sha256sum -c {archive}.sha256 || shasum -a 256 -c {archive}.sha256) 2>/dev/null"
    ));
    let listing = sh(&format!("tar -tzf {archive}"));
    let mut files: Vec<_> = listing
        .lines()
        .filter(|line| !line.ends_with('/'))
        .map(|line| line.strip_prefix(&format!("{name}/")).unwrap())
        .collect();
    files.sort_unstable();
    assert_eq!(
        files,
        [
            "CHANGELOG.md",
            "DEPLOYMENT.md",
            "LICENSE",
            "README.md",
            "rust-ptt"
        ]
    );

    sh(&format!("tar -xzf {archive}"));
    let version = sh(&format!("./{name}/rust-ptt --version"));
    assert!(version.contains(env!("CARGO_PKG_VERSION")));

    fs::remove_dir_all(&scratch).unwrap();
}
