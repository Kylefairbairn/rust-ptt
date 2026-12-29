# Project Tasks

## Milestone 1 - UDP Text Messaging

Status: Passed

### Requirements

- Use Rust and Tokio.
- Accept local and remote socket addresses.
- Allow two peers to exchange text messages.
- Support simultaneous sending and receiving.
- Exit cleanly on Ctrl+C.
- Handle invalid input without crashing.
- Add structured logging.
- Include automated tests.
- Document how to run two peers.

### Acceptance Criteria

- [ ] Project builds successfully.
- [ ] Two processes exchange messages over UDP.
- [ ] Both peers can send and receive.
- [ ] Ctrl+C shuts down cleanly.
- [ ] Oversized messages are rejected safely.
- [ ] Automated tests pass.
- [ ] Clippy passes.
- [ ] README includes working commands.

## Milestone 2 - Push-to-Talk State

Status: Passed

### Requirements

- Keep push-to-talk state in a separate module.
- Start in Idle, move to Transmitting on press, and return to Idle on release.
- Handle a repeated press or release safely without changing state.
- Enable push-to-talk with cargo run -- <local> <peer> --ptt.
- Use /press and /release to control the state.
- In push-to-talk mode, send text only while transmitting.
- Receive messages in either state.
- Log state changes.
- Preserve existing behavior without --ptt.
- Include automated tests.
- Document the push-to-talk commands.

### Acceptance Criteria

- [ ] Project builds successfully.
- [ ] Press and release change state correctly.
- [ ] Repeated press or release leaves the state unchanged.
- [ ] Text is sent only while transmitting in push-to-talk mode.
- [ ] Messages are received in either state.
- [ ] State changes are logged.
- [ ] Ctrl+C shuts down cleanly in either state.
- [ ] The two-argument command works as before.
- [ ] Automated tests pass.
- [ ] Clippy passes.
- [ ] README includes working push-to-talk commands.

## Milestone 3 - Audio Capture and Playback

Status: Passed

### Requirements

- Keep audio capture and playback in a separate module.
- Enable voice mode with cargo run -- <local> <peer> --voice.
- Use the default input and output audio devices.
- Reuse the push-to-talk state and the /press and /release commands.
- Capture and send audio only while transmitting.
- Play received audio in either state.
- Send uncompressed audio in fixed-size frames over UDP.
- Keep audio buffers and packets bounded in size.
- Ignore malformed audio packets and packets from other addresses.
- Report audio device errors clearly.
- Log when audio starts and stops, without logging every frame.
- Preserve existing text and --ptt behavior.
- Include automated tests that do not need audio hardware.
- Document voice mode and its system dependencies.

### Acceptance Criteria

- [ ] Project builds successfully.
- [ ] Audio is sent only while transmitting.
- [ ] Audio sent by one peer reaches the other peer's playback.
- [ ] Audio is received in either state.
- [ ] Audio buffers and packets have bounded sizes.
- [ ] Invalid audio packets are ignored safely.
- [ ] A missing audio device produces a clear error.
- [ ] Ctrl+C shuts down cleanly in either state.
- [ ] Existing text and --ptt modes work as before.
- [ ] Automated tests pass without audio hardware.
- [ ] Clippy passes.
- [ ] README includes working voice commands.

## Milestone 4 - Opus

Status: Passed

### Requirements

- Keep audio encoding and decoding in a separate module.
- Encode and decode voice frames with Opus.
- Replace uncompressed audio in voice mode with Opus.
- Keep encoded packets bounded in size.
- Drop malformed Opus packets safely.
- Report encoder and decoder errors clearly.
- Preserve existing text and --ptt behavior.
- Include automated tests that do not need audio hardware.
- Document the Opus format and any new system dependencies.

### Acceptance Criteria

- [ ] Project builds successfully.
- [ ] An encoded frame decodes to audio of the same length.
- [ ] Encoded voice frames are smaller than uncompressed frames.
- [ ] Opus audio sent by one peer reaches the other peer's playback.
- [ ] Encoded packets have bounded sizes.
- [ ] Malformed Opus packets are dropped safely.
- [ ] Ctrl+C shuts down cleanly.
- [ ] Existing text and --ptt modes work as before.
- [ ] Automated tests pass without audio hardware.
- [ ] Clippy passes.
- [ ] README documents Opus voice mode.

## Milestone 5 - Encrypted Transport

Status: Passed

### Requirements

- Keep secure transport in a separate module.
- Encrypt and authenticate all voice traffic.
- Use an established protocol and a maintained library.
- Do not design custom cryptographic algorithms.
- Authenticate peers with a pre-shared key.
- Read the key from an environment variable.
- Refuse to start voice mode without a valid key.
- Never print, log, or commit the key.
- Drop tampered, replayed, and unauthenticated packets.
- Keep handshake attempts and encrypted packets bounded.
- Preserve existing text and --ptt behavior, documented as unencrypted.
- Include automated tests that do not need audio hardware.
- Document how to generate and supply the key.

### Acceptance Criteria

- [ ] Project builds successfully.
- [ ] Two peers with the same key exchange encrypted audio.
- [ ] A peer with a different key cannot exchange audio.
- [ ] Voice mode refuses to start with a missing or invalid key.
- [ ] Tampered, replayed, and unencrypted packets are dropped.
- [ ] Encrypted packets have bounded sizes.
- [ ] The key does not appear in output or logs.
- [ ] Ctrl+C shuts down cleanly.
- [ ] Existing text and --ptt modes work as before.
- [ ] Automated tests pass without audio hardware.
- [ ] Clippy passes.
- [ ] README explains key setup and includes working commands.

## Milestone 7 - Network Impairment Testing

Status: Passed

### Requirements

- Keep network impairment simulation in a separate, test-only module.
- Simulate packet loss, burst loss, delay, jitter, reordering, duplication, and corruption.
- Use a seeded generator so results are repeatable.
- Test the encrypted handshake and voice traffic under these impairments.
- Test voice sessions end to end over impaired UDP links.
- Do not add jitter buffering or loss recovery, which belong to Milestone 6.
- Preserve existing text, --ptt, and --voice behavior.
- Include automated tests that do not need audio hardware.
- Document how to run the tests and how voice mode behaves on an impaired network.

### Acceptance Criteria

- [ ] Project builds successfully.
- [ ] The same seed produces the same impairments.
- [ ] The handshake completes despite moderate packet loss.
- [ ] Surviving voice packets are delivered once and in order.
- [ ] Duplicated and corrupted packets are not played.
- [ ] Audio resumes after a network outage.
- [ ] Voice sessions shut down cleanly during impairments.
- [ ] Existing modes work as before.
- [ ] Automated tests pass without audio hardware.
- [ ] Clippy passes.
- [ ] README documents impairment testing and expected behavior.

## Milestone 8 - Packaging and Documentation

Status: Passed

### Requirements

- Support --help and --version.
- Add package metadata to Cargo.toml.
- Provide a script that builds a release binary and packages it with documentation in an archive.
- Provide a checksum for the archive.
- Keep build output out of version control and never package keys.
- Document installation, supported platforms, and troubleshooting.
- Document how to run on a Raspberry Pi and in WSL.
- Preserve existing text, --ptt, and --voice behavior.
- Include automated tests.

### Acceptance Criteria

- [ ] Project builds successfully.
- [ ] --help describes the available modes and --version prints the version.
- [ ] The packaging script produces an archive containing a working binary and documentation.
- [ ] The archive checksum can be verified.
- [ ] The archive contains no keys.
- [ ] Existing modes work as before.
- [ ] Automated tests pass.
- [ ] Clippy passes.
- [ ] Documentation covers installation, troubleshooting, Raspberry Pi, and WSL.
