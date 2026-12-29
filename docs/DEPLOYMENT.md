# Installing and deploying rust-ptt

## Supported platforms

| Platform | Text and `--ptt` | `--voice` |
| --- | --- | --- |
| Linux with PulseAudio or PipeWire | Yes | Yes |
| Windows | Yes | Yes |
| macOS 14.2 or newer | Yes | Yes |
| WSL2 with WSLg | Yes | Unreliable; see below |
| Other Unix systems | Expected to work | Needs a PulseAudio server |

The project has been built and tested on x86_64 Windows and on x86_64 Linux under WSL2.
The macOS build has been compile-checked for aarch64 but not run on a Mac.

## Build and install

Install Rust 1.98 or newer from <https://rustup.rs>. Distribution packages of
Rust are often too old. You also need a C linker, such as `build-essential`
on Debian and Ubuntu, the Microsoft C++ build tools on Windows, or
`xcode-select --install` on macOS.

    cargo install --path . --locked
    rust-ptt --version
    rust-ptt --help

## Create a release archive

    sh scripts/package.sh

This builds an optimized binary and writes two files to `dist/`:

- `rust-ptt-<version>-<target>.tar.gz` holds the binary, `README.md`, and this
  guide. The script copies only these files, so keys are never included.
- `rust-ptt-<version>-<target>.tar.gz.sha256` holds the archive's checksum.

To install from an archive (on macOS, use `shasum -a 256 -c` to check it):

    sha256sum -c rust-ptt-*.tar.gz.sha256
    tar -xzf rust-ptt-*.tar.gz
    cd rust-ptt-*/
    ./rust-ptt --help

## Raspberry Pi

A binary built for an x86_64 PC does not run on a Raspberry Pi. Build on the
Pi or cross-compile for it.

### Requirements

- 64-bit Raspberry Pi OS is recommended.
- A USB microphone or USB headset. The Pi 4 has no built-in microphone.
- A running PulseAudio or PipeWire server. The desktop edition of Raspberry
  Pi OS (Bookworm and later) includes PipeWire. The Lite edition does not.

### Build on the Pi

    sudo apt install build-essential
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
    # Open a new shell, then from the project directory:
    sh scripts/package.sh

### Cross-compile from an x86_64 PC

A statically linked musl build avoids glibc version mismatches between the PC
and the Pi:

    sudo apt install gcc-aarch64-linux-gnu
    rustup target add aarch64-unknown-linux-musl
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-gnu-gcc \
        sh scripts/package.sh aarch64-unknown-linux-musl

Copy both files from `dist/` to the Pi and install as shown above.

### Set up audio on Raspberry Pi OS Lite

    sudo apt install pipewire pipewire-pulse wireplumber pulseaudio-utils
    sudo loginctl enable-linger "$USER"

Reboot, log in again, and check that the devices appear:

    pactl info
    pactl list short sources
    pactl list short sinks

Choose the headset with `pactl set-default-source <name>` and
`pactl set-default-sink <name>`. If the only source ends in `.monitor`, no
microphone was found and voice mode would capture the Pi's own output.

Run `rust-ptt` as your normal user. It finds the audio server through
`XDG_RUNTIME_DIR`, which a normal login sets. Use a release build on the Pi,
because unoptimized debug builds use much more CPU.

## Windows

The README has the PowerShell commands for creating a key and starting voice
mode. To cross-compile a Windows executable from Linux:

    sudo apt install gcc-mingw-w64-x86-64
    rustup target add x86_64-pc-windows-gnu
    sh scripts/package.sh x86_64-pc-windows-gnu

## macOS

Build on the Mac with `cargo install --path . --locked` or
`sh scripts/package.sh`. Cross-compiling from Linux or Windows requires
Apple's SDK and is not covered here. On an Apple silicon Mac, you can build
for Intel Macs:

    rustup target add x86_64-apple-darwin
    sh scripts/package.sh x86_64-apple-darwin

- macOS asks for microphone access the first time you transmit. If access is
  denied, the microphone delivers silence. Enable it for your terminal app in
  System Settings > Privacy & Security > Microphone.
- On macOS 15 and later, a terminal app other than Apple's Terminal may need
  local network access. Until it is granted, sending can fail with
  `No route to host`.
- Bluetooth headsets can change sample rate when their microphone opens. If
  that stops transmission, type `/press` again.
- Find the Mac's address with `ipconfig getifaddr en0`.

## WSL

Prefer the native Windows build for voice. WSLg's audio output can freeze
when playback starts after an idle period
([microsoft/wslg#1315](https://github.com/microsoft/wslg/issues/1315)).

WSLg forwards audio between WSL and the default Windows devices. Select the
headset as the default input and output in Windows, and allow microphone
access for desktop apps in Windows privacy settings.

WSLg audio can be unreliable. Latency is often high, and the audio server can
stop responding. If `rust-ptt` reports `audio server did not respond`, run
`wsl --shutdown` from Windows and reopen WSL.

By default WSL sits behind NAT, so another computer cannot reach it directly
and voice mode rejects packets whose source address was rewritten. On
Windows 11 22H2 or later, enable mirrored networking in
`%UserProfile%\.wslconfig`:

    [wsl2]
    networkingMode=mirrored

Then run `wsl --shutdown`. You may also need to allow inbound UDP in the
Windows and Hyper-V firewalls, for example in an administrator PowerShell:

    New-NetFirewallHyperVRule -Name rust-ptt -DisplayName rust-ptt `
        -Direction Inbound -VMCreatorId '{40E0AC32-46A5-438A-A0B2-2B479E8F2E90}' `
        -Protocol UDP -LocalPorts 7000

## Connect two computers

On computer A (192.168.1.10):

    export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
    ./rust-ptt 0.0.0.0:7000 192.168.1.20:7000 --voice

On computer B (192.168.1.20), with the same key:

    export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
    ./rust-ptt 0.0.0.0:7000 192.168.1.10:7000 --voice

Allow UDP port 7000 through each firewall.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| `RUST_PTT_KEY is not set` or `is invalid` | Export the same 64-character hex key in each shell. |
| `no PulseAudio or PipeWire audio server found` | Install or start the audio server and confirm `$XDG_RUNTIME_DIR/pulse/native` exists. |
| `audio server did not respond` | Restart the audio server, or run `wsl --shutdown` in WSL. |
| `stopped transmitting` | The microphone failed or sent no audio for 5 seconds. Check it and type `/press` again. |
| `no secure session` | Check that the keys match, each side uses the other's address and port, and UDP is allowed. Then type `/press`. |
| `unexpected sender` | The other peer's packets come from a different address than configured, often because of NAT or a VPN. |
| Connected but silent | Check the default devices and mute state in the system sound settings, or with `pactl` or `wpctl status` on Linux. Check microphone permission on Windows and macOS. |
| `Address already in use` | Stop the other process or choose another port. |
| `Exec format error` or `cannot execute binary file` | The binary was built for a different CPU or operating system. |
| `GLIBC_... not found` | Build on the target machine or use a musl target. |
| The program exits at once in the background | It exits when standard input closes, so run it in a terminal. |

Set `RUST_LOG=debug` to see every dropped packet.
