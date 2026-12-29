# rust-ptt

**A private walkie-talkie for two computers on the same network.**

rust-ptt lets two people talk to each other over their home or office network. Your voice is encrypted, so only someone with your secret key can listen. It runs in a terminal window, and you type short commands to start and stop talking.

## Why use rust-ptt?

- **Private LAN voice:** Talk over a home, office, classroom, or lab network without sending voice through a hosted service.
- **A small, focused tool:** Use a terminal-based push-to-talk workflow when you do not need a full conferencing application.
- **Learning and experimentation:** Explore Rust, UDP networking, push-to-talk state, audio capture, Opus encoding, and encrypted transport in a compact project.
- **Temporary or trusted-network communication:** Start two peers for a short conversation, then stop them when you are finished.

Voice mode is encrypted with a shared pre-shared key. Text mode is intentionally a simple networking example and is **not encrypted**.

## What you need

- **Two computers on the same network**, such as the same Wi-Fi. You can also [try it on one computer](#try-it-on-one-computer) first.
- **Windows, macOS, or Linux on each computer.** Ubuntu, Debian, and Raspberry Pi OS are examples of Linux. You can mix any of them.
- **A microphone and speakers or headphones** on each computer. Headphones work best because they prevent echo.

The steps below are for Linux. For other computers, start here:

- [Using Windows](#using-windows)
- [Using a Mac](#using-a-mac)
- [Example: connect a Windows PC and a Mac](#example-connect-a-windows-pc-and-a-mac)
- [Build for each platform](#build-for-each-platform)

## Step 1: Install the tools

Do this on **both** computers. Open a terminal, then paste each command and press Enter.

On Ubuntu, Debian, or Raspberry Pi OS, install the build tools:

```sh
sudo apt install build-essential curl
```

Then install Rust, which is needed to build the program. Press Enter when the installer asks you to choose an option.

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

When it finishes, close the terminal and open a new one.

## Step 2: Get the program

Get a copy of the public repository on **both** computers:

```sh
git clone https://github.com/Kylefairbairn/rust-ptt.git
```

If you downloaded the repository as a ZIP file instead, unzip it first.

In the terminal, go into that folder. Change `~/rust-ptt` to wherever you saved it:

```sh
cd ~/rust-ptt
```

Run every `cargo run` command in this guide from inside that folder. The first run takes a few minutes while the program is built.

## Step 3: Create a secret key

The key works like a password that both computers share. Create it **once, on the first computer**:

```sh
(umask 077; head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > ~/.rust-ptt-key)
```

This saves the key in a hidden file in your home folder. You won't see any output. Running the command again replaces the key, so do this only the first time.

## Step 4: Find each computer's address

On **each** computer, run:

```sh
hostname -I
```

Write down the first number it shows, for example `192.168.1.10`.

## Step 5: Copy the key to the second computer

The repository is public, but the key must remain private. Copy only the key file; do not commit it or upload it to GitHub.

On the **first** computer, run this command. Replace `alex` with your username on the second computer and `192.168.1.20` with that computer's address:

```sh
scp ~/.rust-ptt-key alex@192.168.1.20:~/.rust-ptt-key
```

This needs SSH turned on for the second computer. If it doesn't work, copy the key file with a USB drive. In most Linux file managers, **Ctrl+H** shows hidden files. Save the file in the second computer's home folder and keep the name `.rust-ptt-key`.

Keep the key private. Don't email it, upload it, or paste it into a public issue or chat.

## Step 6: Start the program

These examples assume the first computer is `192.168.1.10` and the second is `192.168.1.20`. **On each computer, enter the other computer's address.** Leave `0.0.0.0:7000` unchanged.

On the **first** computer:

```sh
export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
cargo run -- 0.0.0.0:7000 192.168.1.20:7000 --voice
```

On the **second** computer:

```sh
export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
cargo run -- 0.0.0.0:7000 192.168.1.10:7000 --voice
```

You're connected when both screens show `secure session established`.

### Network address rules

- 0.0.0.0 is a local bind address only. Never use it as the peer address.
- Each peer address must be the other computer's real LAN address.
- The peer port must match the other computer's local port.
- A successful ping tests ICMP only; it does not prove that UDP is allowed.
- Allow inbound UDP on the selected port in both computers' firewalls.
- If you see no secure session, verify the key, addresses, ports, and firewall rules on both sides before retrying with /press.


## Step 7: Talk

| To do this | Do this |
| --- | --- |
| Start talking | Type `/press` and press Enter |
| Stop talking | Type `/release` and press Enter |
| Quit | Press **Ctrl+C** |

Your microphone is on only between `/press` and `/release`. You can always hear the other person, even while you're talking.

**Next time:** go into the project folder and repeat Steps 6 and 7.

## Try it on one computer

Follow Steps 1 to 3, then open two terminal windows in the project folder.

In the first window:

```sh
export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
cargo run -- 127.0.0.1:7000 127.0.0.1:7001 --voice
```

In the second window:

```sh
export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
cargo run -- 127.0.0.1:7001 127.0.0.1:7000 --voice
```

Wait until **both** windows show `secure session established`. Then put on headphones and type `/press` in one window. You should hear your own voice.

## Send text instead

Text messages need no key, microphone, or speakers.

> **Warning:** Text messages are **not encrypted or protected**. Other people on the network could read them or send fake ones. Only voice mode (`--voice`) is encrypted.

To try it on one computer, open two terminal windows. In the first:

```sh
cargo run -- 127.0.0.1:7000 127.0.0.1:7001
```

In the second:

```sh
cargo run -- 127.0.0.1:7001 127.0.0.1:7000
```

Type a message and press Enter. It appears in the other window. Press **Ctrl+C** to quit.

### Text with push-to-talk

Add `--ptt` to the end of both commands. In the first window:

```sh
cargo run -- 127.0.0.1:7000 127.0.0.1:7001 --ptt
```

In the second:

```sh
cargo run -- 127.0.0.1:7001 127.0.0.1:7000 --ptt
```

Type `/press` before sending messages and `/release` when you're done. You receive messages at any time.

## Using Windows

On Windows, run rust-ptt directly in PowerShell. This is more reliable than WSL.

1. Install Rust for Windows from [rustup.rs](https://rustup.rs) and follow its prompts to install the build tools it asks for. Then open a new PowerShell window.
2. In Windows sound settings, choose your headset as the default microphone and speakers. In Windows privacy settings, allow desktop apps to use the microphone.
3. Go into the project folder:

```powershell
cd $HOME\rust-ptt
```

4. Create the secret key once, on the first computer:

```powershell
$bytes = New-Object byte[] 32
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
-join ($bytes | ForEach-Object { $_.ToString("x2") }) | Set-Content -NoNewline $HOME\.rust-ptt-key
```

5. Find this computer's address with `ipconfig` and look for **IPv4 Address**. Copy the key file to the other computer's home folder.
6. Start the program, using the other computer's address:

```powershell
$env:RUST_PTT_KEY = Get-Content $HOME\.rust-ptt-key
cargo run -- 0.0.0.0:7000 192.168.1.20:7000 --voice
```

If Windows Firewall asks, allow access on private networks. Then use `/press` and `/release` as in Step 7.

To try it on one Windows computer, open two PowerShell windows, set `$env:RUST_PTT_KEY` in both, and run one of these in each:

```powershell
cargo run -- 127.0.0.1:7000 127.0.0.1:7001 --voice
```

```powershell
cargo run -- 127.0.0.1:7001 127.0.0.1:7000 --voice
```

### Using WSL

WSL's built-in audio has a [known bug](https://github.com/microsoft/wslg/issues/1315) that can freeze it, so use the Windows steps above for voice. If WSL audio freezes, run `wsl --shutdown` in PowerShell. Connecting from WSL to another computer also needs mirrored networking, described in the deployment guide.

## Using a Mac

You need macOS 14.2 or newer. Both Apple silicon and Intel Macs work. Open the **Terminal** app and run these commands there.

1. Install Apple's command line tools. Click **Install** when asked and wait for it to finish. If it says the tools are already installed, continue.

```sh
xcode-select --install
```

2. Install Rust. Press Return when the installer asks you to choose an option, then close Terminal and open it again.

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

3. Go into the project folder:

```sh
cd ~/rust-ptt
```

4. Create the secret key once, on the first computer. Skip this if you are copying a key from the other computer.

```sh
(umask 077; head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n' > ~/.rust-ptt-key)
```

5. Find this Mac's address. If this prints nothing, open **System Settings > Network**, click your connection, then **Details**, and look for **IP address**.

```sh
ipconfig getifaddr en0
```

6. Start the program, using the other computer's address:

```sh
export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
cargo run -- 0.0.0.0:7000 192.168.1.10:7000 --voice
```

Click **Allow** whenever macOS asks about the microphone, incoming connections, or the local network. Then use `/press` and `/release` as in Step 7. To quit, press **Control+C**.

To try it on one Mac, use the commands in [Try it on one computer](#try-it-on-one-computer).

## Example: connect a Windows PC and a Mac

This example starts with the project on the Windows PC in `C:\Users\sam\rust-ptt`. Replace these values with your own:

| | Windows PC | Mac |
| --- | --- | --- |
| Address | `192.168.1.10` | `192.168.1.20` |
| Username | `sam` | `alex` |
| Where to type | PowerShell | Terminal |

Before you start, install Rust on the PC (step 1 of [Using Windows](#using-windows)) and install the tools and Rust on the Mac (steps 1 and 2 of [Using a Mac](#using-a-mac)).

### 1. On the Mac: allow file transfers and find your details

Open **System Settings > General > Sharing** and turn on **Remote Login**. Then run:

```sh
whoami
ipconfig getifaddr en0
```

The first line is your Mac username and the second is the Mac's address.

### 2. On the Windows PC: create the key and send everything to the Mac

Find the PC's address. Look for **IPv4 Address** under your Wi-Fi or Ethernet adapter.

```powershell
ipconfig
```

Create the secret key. Skip these three lines if you already have one.

```powershell
$bytes = New-Object byte[] 32
[Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($bytes)
-join ($bytes | ForEach-Object { $_.ToString("x2") }) | Set-Content -NoNewline $HOME\.rust-ptt-key
```

Pack up the project and copy it and the key to the Mac. Type `yes` if asked whether to continue, then enter the password you use to log in to the Mac.

```powershell
cd $HOME\rust-ptt
tar -czf $HOME\rust-ptt-src.tar.gz Cargo.toml Cargo.lock src tests docs scripts README.md
scp "$HOME/rust-ptt-src.tar.gz" "$HOME/.rust-ptt-key" alex@192.168.1.20:
```

### 3. On the Mac: unpack and build

```sh
chmod 600 ~/.rust-ptt-key
mkdir -p ~/rust-ptt
tar -xzf ~/rust-ptt-src.tar.gz -C ~/rust-ptt
cd ~/rust-ptt
cargo build --release
```

You can now turn **Remote Login** off again.

### 4. On the Windows PC: build

```powershell
cd $HOME\rust-ptt
cargo build --release
```

### 5. Start both sides

On the **Windows PC**, use the **Mac's** address:

```powershell
$env:RUST_PTT_KEY = Get-Content $HOME\.rust-ptt-key
.\target\release\rust-ptt.exe 0.0.0.0:7000 192.168.1.20:7000 --voice
```

On the **Mac**, use the **PC's** address:

```sh
export RUST_PTT_KEY="$(cat ~/.rust-ptt-key)"
./target/release/rust-ptt 0.0.0.0:7000 192.168.1.10:7000 --voice
```

Allow any firewall, network, or microphone prompts on both computers.

### 6. Talk

When both screens show `secure session established`, type `/press` on either computer and speak. The other person hears you. Type `/release` when you finish.

**Next time:** go into the `rust-ptt` folder on each computer and repeat steps 5 and 6.

## Build for each platform

`cargo run` builds the program automatically. To get a standalone program file that you can keep or copy to another computer **of the same kind**, build a release version. The easiest way is to build on the computer that will run it.

| Platform | Install first | Build command | Result |
| --- | --- | --- | --- |
| Windows | [Rust for Windows](https://rustup.rs) and the C++ build tools it asks for | `cargo build --release` | `target\release\rust-ptt.exe` |
| Mac (Apple silicon or Intel) | `xcode-select --install`, then [Rust](https://rustup.rs) | `cargo build --release` | `target/release/rust-ptt` |
| Linux | `sudo apt install build-essential curl`, then [Rust](https://rustup.rs) | `cargo build --release` | `target/release/rust-ptt` |
| Raspberry Pi | Same as Linux, run on the Pi | `cargo build --release` | `target/release/rust-ptt` |

Run the build command inside the project folder. Then start the result with `.\target\release\rust-ptt.exe` on Windows or `./target/release/rust-ptt` elsewhere, in place of `cargo run --`.

A program built for one platform does not run on another. For example, `rust-ptt.exe` won't run on a Mac.

### Build on one computer for a different one

This is optional. Building on the target computer is simpler.

**For Windows, from Linux or WSL:**

```sh
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

The result is `target/x86_64-pc-windows-gnu/release/rust-ptt.exe`.

**For a 64-bit Raspberry Pi, from a Linux PC or WSL:**

```sh
sudo apt install gcc-aarch64-linux-gnu
rustup target add aarch64-unknown-linux-musl
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=aarch64-linux-gnu-gcc cargo build --release --target aarch64-unknown-linux-musl
```

The result is `target/aarch64-unknown-linux-musl/release/rust-ptt`.

**For a Mac:** build on the Mac itself. To build for an Intel Mac on an Apple silicon Mac:

```sh
rustup target add x86_64-apple-darwin
cargo build --release --target x86_64-apple-darwin
```

The result is `target/x86_64-apple-darwin/release/rust-ptt`.

## Using a Raspberry Pi

Plug in a USB microphone or USB headset, because a Raspberry Pi has no built-in microphone. Recent versions of Raspberry Pi OS with the desktop include the audio software you need. For Raspberry Pi OS Lite, follow the deployment guide.

## If something goes wrong

| What you see | What to do |
| --- | --- |
| `cargo: command not found` | Close the terminal and open a new one. If that fails, repeat Step 1. |
| ``linker `cc` not found`` | On Linux, run `sudo apt install build-essential`. On a Mac, run `xcode-select --install`. |
| ``linker `link.exe` not found`` | Install the Microsoft C++ build tools that the Rust installer offers. |
| ``could not find `Cargo.toml` `` | Go into the project folder with `cd`, as in Step 2. |
| `RUST_PTT_KEY is not set` or `is invalid` | Check that the key file is on this computer, then run both commands in Step 6 again. |
| `no secure session` or `not connected to the other side yet` | Start the program in the other window or on the other computer. Make sure both use the same key and each one uses the other's address. Then type `/press` to try again. |
| Still no connection | Check that both computers are on the same network. If you use the `ufw` firewall, run `sudo ufw allow 7000/udp` on both. On Windows, allow rust-ptt through the firewall on private networks. On a Mac, allow it in **System Settings > Network > Firewall** and, if listed, in **Privacy & Security > Local Network**. |
| `No route to host` on a Mac | Allow local network access if macOS asks, then type `/press`. Also check the other computer's address. |
| `no PulseAudio or PipeWire audio server found` | Your system is missing its audio service. See the deployment guide. |
| `stopped transmitting` | The microphone had a problem. Check that it is plugged in and allowed in your settings, then type `/press` again. |
| `audio server did not respond` | Restart the computer. In WSL, run `wsl --shutdown` in Windows PowerShell, or use the Windows version. |
| Connected, but you hear nothing | Check the volume and choose the right microphone and speakers in your sound settings. On a Mac, turn on access for **Terminal** in **System Settings > Privacy & Security > Microphone**, then reopen Terminal. |
| `Address already in use` | The program is probably already running. Close the other copy. |

You'll find more help in the deployment guide: `docs/DEPLOYMENT.md` in the project folder, or `DEPLOYMENT.md` in a packaged download.

## Good to know

- rust-ptt connects exactly two computers on the same local network. It isn't designed for use across the internet.
- On weak Wi-Fi, you may hear gaps or clicks.
- This is an early project. So far it has been run on Windows and on Linux inside WSL. The Mac version has been compile-checked but has not yet been run on a real Mac.

## For developers

<details>
<summary>Requirements and building</summary>

- Building requires Rust 1.98 or newer and a system linker. Audio, Opus, and encryption are pure Rust, so no audio or codec development libraries are needed.
- Voice mode uses the default input and output devices. The `cpal` library provides WASAPI on Windows and CoreAudio on macOS 14.2 or newer. There, devices run in their default format and rust-ptt converts to and from 16 kHz mono. On Linux it needs a PulseAudio or PipeWire (`pipewire-pulse`) server on a local Unix socket.
- A microphone error returns the session to idle and leaves it running. Losing the output device ends the session.
- `cargo run -- --help` lists the options and `cargo run -- --version` prints the version.
- `cargo install --path . --locked` installs the `rust-ptt` command.
- `sh scripts/package.sh` writes a release archive and its SHA-256 checksum to `dist/`.
- `openssl rand -hex 32` is another way to generate a key.

</details>

<details>
<summary>Audio format</summary>

- Audio is 16 kHz mono, 16-bit PCM, in 20 ms frames of 320 samples.
- Each frame is encoded with Opus in VoIP mode at a constant 24 kbit/s. That is 60 bytes per frame, compared with 640 bytes uncompressed. Encoded frames are limited to 256 bytes.
- Capture and playback each buffer at most 10 frames (200 ms) and drop audio beyond that.
- The microphone is opened only while transmitting. Voice mode does not send text.

</details>

<details>
<summary>Security and networking</summary>

- `RUST_PTT_KEY` holds a 256-bit pre-shared key as 64 hexadecimal characters. Voice mode refuses to start without a valid key.
- Voice traffic uses the Noise protocol (`Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`) through the `snow` library. Each session negotiates fresh keys. Encrypted packets are at most 281 bytes.
- Malformed, unencrypted, tampered, and replayed packets are dropped, along with packets from any address other than the configured peer.
- The configured peer address must match the source address of that peer's packets, so NAT between peers breaks voice mode.
- A peer makes up to 10 handshake attempts, one per second. After that it still accepts a handshake from the other peer, and `/press` starts another round.

</details>

<details>
<summary>Text mode details</summary>

- Text mode and `--ptt` mode are unencrypted and unauthenticated.
- Messages are UTF-8 and limited to 1,024 bytes. Empty, oversized, and non-UTF-8 input is rejected or ignored.
- Repeating `/press` or `/release` prints a warning and leaves the state unchanged.
- Each peer keeps its own push-to-talk state, so both can transmit at once. Ctrl+C works in either state.
- In plain text mode, `/press` and `/release` are sent as ordinary text.

</details>

<details>
<summary>Testing and poor network conditions</summary>

Run all tests with `cargo test`, or only the network impairment tests with `cargo test impairment`. No audio hardware is needed.

The impairment tests simulate loss, burst loss, delay, jitter, reordering, duplication, and corruption with a seeded generator. The simulator is compiled only for tests.

There is no jitter buffer or loss recovery:

- Lost, out-of-order, and corrupted packets are skipped. Duplicates play once.
- Network delay passes straight through to playback.
- The handshake retries for about 10 seconds. After a longer outage at startup, `/press` tries again.
- An established session resumes by itself when the network returns.

</details>
