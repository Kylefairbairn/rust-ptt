# Contributing to rust-ptt

Thanks for helping improve rust-ptt.

## Development setup

Install Rust 1.98 or newer, clone the repository, and run the commands from the project directory:

~~~sh
git clone https://github.com/Kylefairbairn/rust-ptt.git
cd rust-ptt
~~~

Voice-mode tests do not require audio hardware. Manual voice testing does require two reachable peers, microphones, speakers or headphones, and the same 64-character hexadecimal key.

## Required checks

Before opening a pull request, run:

~~~sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
~~~

If you change packaging or documentation, also run:

~~~sh
sh scripts/package.sh
~~~

Do not commit `.rust-ptt-key`, files ending in `.key`, credentials, or personal network configuration.

## Development helper

The optional `grok_start.py` script watches for Milestone 1 review readiness and can invoke the local `grok` command to save a review. It is not required to build, test, run, or package rust-ptt.

## Pull requests and issues

Keep pull requests focused and explain the user-visible behavior they change. Include tests for behavior changes and describe manual verification when hardware or multiple machines are required.

For security concerns, follow [SECURITY.md](./SECURITY.md) instead of opening a public issue.
