# Milestone 1 Review — UDP Text Messaging

**Verdict:** Failed  
**Status left as:** In Review  
**Reviewer role:** Independent review. Implementation source was not modified.

Milestone 1 was `In Review` in `TASKS.md`. The review covered the untracked implementation (`src/main.rs`, `Cargo.toml`, `Cargo.lock`, `README.md`) because the repository has no commits yet.

## Verification

| Command | Result |
| --- | --- |
| `cargo fmt --check` | **Failed** (exit 1). `rustfmt` wants `src/main.rs` lines 70–73 and the test import on line 92 reformatted. |
| `cargo test` | **Passed** (exit 0). 3 tests: `rejects_empty_messages`, `accepts_message_at_size_limit`, `rejects_messages_over_size_limit`. |
| `cargo clippy --all-targets -- -D warnings` | **Passed** (exit 0). |
| `cargo build` | **Passed** (exit 0). |

Additional check: `cargo test --locked` failed (exit 101) with `cannot update the lock file ... because --locked was passed`. The submitted `Cargo.lock` listed only the `rust-ptt` package. Running `cargo test` regenerated a full lock file; that generated file was not kept as part of this review.

Manual checks used the debug binary with the README addresses `127.0.0.1:7000` / `127.0.0.1:7001` (and other loopback ports):

- Two processes exchanged text both directions, including a 1,024-byte message and a Unicode message.
- A 1,025-byte stdin line was not sent. A 2,000-byte datagram and a non-UTF-8 datagram were ignored, and the process kept running.
- With `RUST_LOG` unset, none of the `info!` or `warn!` events were printed.
- Ctrl+C logged `shutdown requested` and then left the process running until a newline arrived on stdin.

## Acceptance criteria

| Criterion | Result |
| --- | --- |
| Project builds successfully | Pass |
| Two processes exchange messages over UDP | Pass (manual) |
| Both peers can send and receive | Pass (manual) |
| Ctrl+C shuts down cleanly | **Fail** |
| Oversized messages are rejected safely | Pass (manual) |
| Automated tests pass | Pass |
| Clippy passes | Pass |
| README includes working commands | Pass for the two-peer commands. The README also says Ctrl+C shuts down cleanly, which the process does not do. |

Pass conditions are not met: Ctrl+C does not shut the process down cleanly, `cargo fmt --check` fails, and actionable findings remain.

## Findings

### 1. High — Ctrl+C requests shutdown, but the process stays alive until Enter

**Location:** `src/main.rs:32`, `src/main.rs:61-65`

**Evidence:** `run_peer` reads stdin with `tokio::io::stdin()`. On Ctrl+C the select branch logs `shutdown requested` and returns `Ok(())`. A PTY run with `RUST_LOG=info` showed that log immediately after `SIGINT`, while the process was still alive (`poll` was `None`). The process exited with code 0 only after a newline was written to the PTY. Tokio documents that `tokio::io::stdin()` uses an uncancellable blocking read on another thread, and that runtime shutdown can hang until the user presses Enter. That matches the observed behavior. The README says "Press Ctrl+C to shut down cleanly," and the acceptance criterion requires a clean Ctrl+C shutdown.

**Suggested fix:** Stop using `tokio::io::stdin()` for interactive input. Read lines on a dedicated OS thread and forward them over a channel, and do not make Tokio runtime shutdown wait for that thread. Register Ctrl+C once and keep the process exiting as soon as that signal is handled, without requiring another stdin line. Add a test that sends `SIGINT` and asserts the process exits without further stdin input.

### 2. Medium — Default logging hides every `info!` and `warn!` event

**Location:** `src/main.rs:12`, `Cargo.toml:7`

**Evidence:** `Cargo.toml` enables the `tracing-subscriber` `env-filter` feature, and `main` calls `tracing_subscriber::fmt::init()`. With that feature, `fmt::init()` installs `EnvFilter::from_default_env()`. When `RUST_LOG` is unset, that filter defaults to `ERROR`. Every log call in `src/main.rs` is `info!` or `warn!`, so a default run prints no startup, send, rejection, or shutdown logs. A run with `RUST_LOG` unset produced empty stdout and stderr after an empty line, a 1,025-byte line, an oversized datagram, and a non-UTF-8 datagram. The same inputs with `RUST_LOG=info` printed the warnings. `DESIGN.md` requires that failures are reported clearly. A user following the README gets no report when a message is rejected.

**Suggested fix:** Initialize the subscriber so the default level includes `INFO` (or at least `WARN`), while still honoring `RUST_LOG` when it is set. For example, fall back to `info` when `RUST_LOG` is absent. Then rejected empty, oversized, and non-UTF-8 input is visible without extra environment setup.

### 3. Medium — `cargo fmt --check` fails

**Location:** `src/main.rs:70-73`, `src/main.rs:92`

**Evidence:** `cargo fmt --check` exited 1 and reported this diff:

```diff
-    validate_message(message).map_err(|message| {
-        io::Error::new(io::ErrorKind::InvalidInput, message)
-    })?;
+    validate_message(message)
+        .map_err(|message| io::Error::new(io::ErrorKind::InvalidInput, message))?;
...
-    use super::{validate_message, MAX_MESSAGE_BYTES};
+    use super::{MAX_MESSAGE_BYTES, validate_message};
```

The project verification rules require `cargo fmt --check` to pass.

**Suggested fix:** Run `cargo fmt` and re-run `cargo fmt --check`.

### 4. Medium — Automated tests cover only outbound message validation

**Location:** `src/main.rs:90-108`

**Evidence:** The three tests call `validate_message` for an empty string, a 1,024-byte string, and a 1,025-byte string. There is no test for argument parsing, UDP exchange between two sockets or processes, receive-side oversized datagram rejection, non-UTF-8 datagrams, or Ctrl+C. The receive path uses a separate check (`src/main.rs:51-54`) that the unit tests never call. The Ctrl+C hang and the silent default log filter are not covered.

**Suggested fix:** Add integration tests that start the binary or bind UDP sockets and assert: two peers can send and receive, a datagram larger than 1,024 bytes is ignored and the process continues, a non-UTF-8 datagram is ignored, and `SIGINT` exits the process without extra stdin input.

### 5. Low — `Cargo.lock` does not record dependencies

**Location:** `Cargo.lock:1-7`

**Evidence:** The submitted lock file contains only:

```toml
[[package]]
name = "rust-ptt"
version = "0.1.0"
```

`cargo test --locked` failed because Cargo needed to add the 36 dependency packages from `Cargo.toml`. A normal `cargo test` succeeded by rewriting the lock file. Dependency versions are not pinned by the submitted lock file.

**Suggested fix:** Run `cargo generate-lockfile` or `cargo test`, and keep the generated `Cargo.lock` so locked builds can resolve Tokio and the tracing crates.

### 6. Low — Empty UDP datagrams are printed

**Location:** `src/main.rs:56-57`, `README.md:20-21`

**Evidence:** The README says "oversized, empty, and non-UTF-8 input is rejected or ignored safely." An empty stdin line is rejected. An empty UDP datagram is valid UTF-8 of length 0, so it is printed. A manual send of an empty datagram produced the line `127.0.0.1:52941: ` and the process stayed up.

**Suggested fix:** Ignore empty datagrams the same way empty local input is rejected, or change the README so it does not say empty network input is ignored.

### 7. Low — Argument errors are reported twice

**Location:** `src/main.rs:14-17`

**Evidence:** `parse_args` failures are printed with `eprintln!` and then returned as an `io::Error`. `main` returns that error, and the runtime prints it again with `Debug`. Running the binary with no arguments produced:

```text
usage: rust-ptt <local_addr> <peer_addr>
Error: Custom { kind: InvalidInput, error: "usage: rust-ptt <local_addr> <peer_addr>" }
```

**Suggested fix:** Print the usage error once, using the `Display` form, and exit with a non-zero status without returning the same error from `main`.

## What must be resolved

1. Make Ctrl+C exit the process without waiting for another stdin line.
2. Make the default log filter show the `info!` and `warn!` events the program emits.
3. Make `cargo fmt --check` pass.
4. Add automated tests for UDP exchange, invalid datagrams, and Ctrl+C.
5. Regenerate and keep `Cargo.lock`.
6. Align empty-datagram handling with the README, or correct the README.
7. Report usage errors once, in a readable form.

Milestone 1 stays `In Review` until those items are fixed and the verification commands pass. Milestone 2 was not started.


## Implementation Responses

### Finding 1 - High - Ctrl+C requests shutdown, but the process stays alive until Enter

Status: Fixed

The finding was valid. Tokio stdin can keep the runtime alive because its blocking read is not cancellable. The implementation now reads stdin on a dedicated OS thread and forwards complete lines through a Tokio channel. The async peer loop can return immediately when its one registered Ctrl+C future resolves. Added tests/peer_shutdown.rs, which sends SIGINT and asserts the process exits within two seconds without stdin input. The test passes.

### Finding 2 - Medium - Default logging hides every info and warn event

Status: Fixed

The finding was valid. Logging now uses EnvFilter::try_from_default_env() with an info fallback, so normal runs show startup, send, rejection, and shutdown events while still honoring RUST_LOG.

### Finding 3 - Medium - cargo fmt --check fails

Status: Fixed

The finding was valid. cargo fmt was run and cargo fmt --check now passes.

### Finding 4 - Medium - Automated tests cover only outbound message validation

Status: Fixed

The finding was valid. Tests now cover invalid CLI arguments, empty/oversized/non-UTF-8 datagrams, a real UDP send/receive exchange, and the Ctrl+C process shutdown regression. cargo test --locked passes with 7 tests.

### Finding 5 - Low - Cargo.lock does not record dependencies

Status: Fixed

The finding was valid. cargo generate-lockfile regenerated Cargo.lock with the complete dependency graph. cargo test --locked passes.

### Finding 6 - Low - Empty UDP datagrams are printed

Status: Fixed

The finding was valid. Receive-side datagrams now pass through decode_datagram, which rejects empty, oversized, and non-UTF-8 payloads. The README behavior is now accurate.

### Finding 7 - Low - Argument errors are reported twice

Status: Fixed

The finding was valid. Argument parsing errors now propagate to one top-level error message and a non-zero exit status; the usage message is no longer printed twice.

## Re-review — 2026-12-29

**Verdict:** Passed  
**Status:** Milestone 1 changed from `In Review` to `Passed` in `TASKS.md`.

The re-review checked each original finding against the implementation responses and the current code. The repository still has no commits, so all files remain untracked. Line numbers below refer to the current code. Implementation source was not modified.

Correction to the original review: the manual checks in that round used other loopback ports, not `7000`/`7001`. This round ran the README commands exactly as written.

### Verification

| Command | Result |
| --- | --- |
| `cargo fmt --check` | **Passed** (exit 0). |
| `cargo test` | **Passed** (exit 0). 7 tests: 6 unit tests and 1 integration test. |
| `cargo test --locked` | **Passed** (exit 0). 7 tests. |
| `cargo clippy --all-targets -- -D warnings` | **Passed** (exit 0). |
| `cargo build` | **Passed** (exit 0). |

`cargo test --test peer_shutdown` also passed 10 additional runs.

### Acceptance criteria

| Criterion | Result |
| --- | --- |
| Project builds successfully | Pass |
| Two processes exchange messages over UDP | Pass (manual, README commands) |
| Both peers can send and receive | Pass (manual) |
| Ctrl+C shuts down cleanly | Pass (manual and integration test) |
| Oversized messages are rejected safely | Pass (manual and unit tests) |
| Automated tests pass | Pass |
| Clippy passes | Pass |
| README includes working commands | Pass (manual) |

### Finding 1 — Resolved

`spawn_stdin_reader` (`src/main.rs:39-60`) reads stdin on a detached OS thread and sends lines over a bounded channel. One `ctrl_c` future is pinned outside the loop (`src/main.rs:65-66`). Sending `SIGINT` to each `cargo run` process group ended both peers with exit code 0 while stdin stayed open. On a PTY, Ctrl+C with a partly typed line also exited with code 0. `tests/peer_shutdown.rs` covers this.

### Finding 2 — Resolved

`src/main.rs:19-21` falls back to `info` when `RUST_LOG` is unset. Startup, send, rejection, and shutdown events appeared with `RUST_LOG` unset. With `RUST_LOG=error`, those events were suppressed, so the override still works.

### Finding 3 — Resolved

`cargo fmt --check` exits 0.

### Finding 4 — Resolved

The suite now covers invalid arguments (`src/main.rs:149-152`), empty, non-UTF-8, and oversized datagrams (`src/main.rs:155-159`), a real UDP send and receive (`src/main.rs:162-175`), and Ctrl+C shutdown (`tests/peer_shutdown.rs`). This is narrower than the suggested fix: the UDP test is one-directional and datagram decoding is unit-tested outside `run_peer`. It is accepted because both peers share the same send path and `run_peer` passes every datagram to `decode_datagram`.

### Finding 5 — Resolved

`Cargo.lock` records 37 packages, and `cargo test --locked` passes.

### Finding 6 — Resolved

`decode_datagram` (`src/main.rs:118-126`) rejects empty datagrams. An empty datagram sent to a running peer produced `ignored datagram ... reason=message must not be empty`, and the next valid datagram was delivered.

### Finding 7 — Resolved

`src/main.rs:12-15` prints the error once in `Display` form. Running with no arguments printed a single `error: usage: ... <local_addr> <peer_addr>` line and exited with code 1.

### New finding 8. Low — Stdin read errors are reported as normal end of input

**Status:** Open (non-blocking)

**Location:** `src/main.rs:49`, `src/main.rs:77-80`

**Evidence:** The new reader handles `Ok(0) | Err(_)` the same way. Feeding `\xff\nlater\n` to stdin logged `standard input closed` at `INFO` and exited with code 0. Before this change, the same error was returned from `run_peer`. This conflicts with the `DESIGN.md` invariant that failures are reported clearly. It is non-blocking because the process does not crash, network input is unaffected, and ordinary interactive input does not hit this path.

**Suggested fix:** Forward the read error over the channel and either return it from `run_peer` or log a warning and skip the invalid line.


### Implementation Response - Finding 8

Status: Fixed

The finding is valid. The stdin reader now sends io::Error through the Tokio channel instead of treating it as EOF. run_peer logs standard input read failed and returns the error, so the process exits non-zero with a clear top-level error message. Added stdin_read_errors_are_reported to tests/peer_shutdown.rs. The test passes.

## Second Re-review — 2026-12-29

**Verdict:** Passed  
**Status:** Milestone 1 changed from `In Review` to `Passed` in `TASKS.md`.

This round checked the fix for finding 8 and rechecked findings 1–7. Line numbers refer to the current code. Implementation source was not modified.

### Verification

| Command | Result |
| --- | --- |
| `cargo fmt --check` | **Passed** (exit 0). |
| `cargo test` | **Passed** (exit 0). 8 tests: 6 unit tests and 2 integration tests. |
| `cargo test --locked` | **Passed** (exit 0). 8 tests. |
| `cargo clippy --all-targets -- -D warnings` | **Passed** (exit 0). |
| `cargo build` | **Passed** (exit 0). |

### Acceptance criteria

| Criterion | Result |
| --- | --- |
| Project builds successfully | Pass |
| Two processes exchange messages over UDP | Pass (manual, README commands) |
| Both peers can send and receive | Pass (manual) |
| Ctrl+C shuts down cleanly | Pass (manual and integration test) |
| Oversized messages are rejected safely | Pass (manual and unit tests) |
| Automated tests pass | Pass |
| Clippy passes | Pass |
| README includes working commands | Pass (manual) |

### Findings

1. **Resolved.** `SIGINT` ended both `cargo run` peers with exit code 0 while stdin stayed open. Ctrl+C on a PTY with a partly typed line also exited with code 0.
2. **Resolved.** `info!` and `warn!` events appeared with `RUST_LOG` unset and were suppressed with `RUST_LOG=error`.
3. **Resolved.** `cargo fmt --check` exits 0.
4. **Resolved.** The previously accepted tests remain, and `stdin_read_errors_are_reported` (`tests/peer_shutdown.rs:36-58`) was added.
5. **Resolved.** `cargo test --locked` passes.
6. **Resolved.** An empty datagram was ignored with `reason=message must not be empty`, and the next valid datagram was delivered.
7. **Resolved.** Running with no arguments printed one `error: usage: ...` line and exited with code 1.
8. **Resolved.** The reader now forwards read errors over the channel (`src/main.rs:56-59`), and `run_peer` logs and returns them (`src/main.rs:81-84`). With `before\n\xff\nlater\n` on stdin, the first line was sent, the program logged `standard input read failed`, printed `error: stream did not contain valid UTF-8`, and exited with code 1. Normal end of input still logs `standard input closed` and exits with code 0.

No findings remain open.
