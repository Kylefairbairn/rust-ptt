# Rust Push-to-Talk

## Goal

Build a Rust application that allows two computers
to exchange voice using push-to-talk.

Start with LAN communication.

## Architecture

Separate the application into components as needed.

- Transport
  Sends and receives network messages.

- Audio
  Captures and plays audio.

- Codec
  Encodes and decodes audio.

- Session
  Manages peer communication and application state.

- CLI
  Handles configuration and user interaction.

## Development Approach

Build one milestone at a time.
Keep components independently testable.
Introduce abstractions when requirements justify them.

## Milestones

1. UDP text messaging
2. Push-to-talk state management
3. Audio capture and playback
4. Opus encoding and decoding
5. Authenticated encrypted transport
6. Jitter buffering and loss handling
7. Network impairment testing
8. Packaging and documentation

## Initial Non-Goals

- Internet peer discovery
- Mobile applications
- Multi-user conferences
- Offline message delivery
- Custom cryptographic algorithms

## Invariants

- The application can shut down cleanly.
- Invalid network input cannot crash the application.
- Network messages have bounded sizes.
- Failures are reported clearly.
- Each milestone has verifiable acceptance criteria.