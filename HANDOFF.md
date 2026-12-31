# Handoff

## Status

M0, M1, M2, and M3 are complete. M3 adds the TUI shell: terminal setup and restore with a panic hook (`src/ui/terminal.rs`), a poll-based event loop with mouse and color support (`src/ui/mod.rs`), pure application state with navigation, a first-launch update prompt, and cooperative wait cancellation (`src/app/mod.rs`), and the config file (`src/config/mod.rs`, plain key=value at `%APPDATA%\nstui\config.txt` on Windows). Running `nstui` with no arguments now starts the shell. `--version` and `-V` still print the version. No endpoint code, network call, login, or update check exists in the shell yet: screens are navigation placeholders, and the update prompt only saves the preference (checks ship in M6).

## Last session

2026-12-31, M3 only. Read AGENTS.md, HANDOFF.md, MASTER.md, and DECISIONS.md in order. Before coding, confirmed CI run 53000480268 on commit 713558e was green. No live API recheck was made, because the shell makes no API calls (the version recheck remains a pre-M4 step). Added two dependencies: ratatui 0.29.0 (default features off, `crossterm` feature) and crossterm 0.28.1 (default features off, `events` and `windows` features). ratatui 0.30.x was rejected because it requires Rust 1.86 or 1.88 against the 1.85.1 pin, and `instability` is pinned at 0.3.10 in Cargo.lock for the same reason (see DECISIONS.md). Implemented `src/config`, `src/app`, `src/ui` (rendering, input translation, event loop, terminal guard), the no-argument TUI entry in `src/main.rs`, and `tests/tui_shell.rs`. Ran format check, clippy with warnings as errors, the full test suite (63 passed, 1 ignored live test), a release build (621,104 bytes, Linux), CLI checks (`--version`, unknown argument exit 2, no-terminal exit 2), and manual PTY smoke tests on the debug and release binaries (prompt answer saves the config, Esc saves nothing, `q` exits 0). Checked off M3 in MASTER.md. Logged every decision and failed attempt in DECISIONS.md, including a repeated clone mistake with the token in the remote URL, scrubbed immediately. Did not start M4.

## Next milestone

M4: Official endpoints. Implement by area. Split into items in MASTER.md as needed and record the split in DECISIONS.md. Recheck the live API version before M4 (pinned at 13 in the client). Before any authenticated call ships, decide credential persistence in a secure store (see Open questions).

Worker rule for M4, from the M3 wait design: never run `Client::execute` on the event loop thread, because it sleeps through rate-limit and backoff waits. Run requests on a worker thread, hand the worker the cancellation flag from `App::begin_wait`, keep the loop polling, and call `App::finish_wait` when the worker reports completion. Cancellation is cooperative: workers must check the flag between attempts.

## In progress

Nothing.

## Blockers

None that stop M4.

Format and lint gate: verified locally in M3 with a full rustup Rust 1.85.1 toolchain (see DECISIONS.md), and CI runs the same checks on every push. CI run 53012011463 on the M3 code commit 43a1e86 passed all steps. Check the CI result after every push.

## Open questions

- License: not chosen (MASTER.md, Open). The user must choose. No LICENSE file exists.
- No authenticated NationStates session was available in M0, M1, M2, or M3. Login-gated form fields (region control, settings, telegrams, change region, UN status) are unverified. Internal endpoint rate limits are unpublished. No authenticated live API call has been made yet.
- Credential persistence: M2 and M3 decided in-memory only (DECISIONS.md). The config file now rejects secret keys outright. Storing X-Pin or autologin on disk needs a secure store decision in M4 (candidate: Windows Credential Manager through an established crate) before any authenticated call ships.
- Disk caching: deferred from M2. The config directory is now decided in M3, but an on-disk cache still needs a stable key derivation, which belongs with the M4 endpoint work.
- SSE streaming (`/api/(bucket)+...`) is not in the M2 transport, which is request and response only. It belongs with the endpoint work in M4.
- Action pinning: CI pins actions to major tags. Full commit SHA pinning is a candidate for M8.
- Toolchain pin: ratatui 0.30.x and the newest transitive crates need Rust 1.86 or 1.88. Raising the Rust 1.85.1 pin is an M8 decision (see the lock warning below).

## Build and test

Toolchain: Rust 1.85.1 (CI pin). Use `--locked` everywhere. Cargo.lock is committed.

- Build: `cargo build --locked`
- Run: `cargo run --locked -- --version`
- Test: `cargo test --locked`
- Release build: `cargo build --release --locked`
- Format check: `cargo fmt --all -- --check`
- Lint (warnings are errors): `cargo clippy --all-targets --locked -- -D warnings`
- Manual live smoke check (never in CI): `NSTUI_LIVE_NATION=testlandia cargo test --locked --test http_client live_ -- --ignored`
- Manual shell smoke check (never in CI): run the built binary in a real terminal, or under a PTY. Press `n` at the first-launch prompt and confirm the config file gains `updates_enabled=false`; press `q` and confirm exit 0. Esc at the prompt must create no config file.

Local status on 2026-12-31: format check, clippy, tests (63 passed, 1 ignored), release build, CLI checks, and PTY smoke checks on debug and release binaries all pass. The ignored live test was not rerun in M3 (no API calls in the shell).

Warning on dependency updates: do not run a blind `cargo update` on the Rust 1.85 pin. The newest `idna_adapter` (1.2.2) and icu 2.4 crates require Rust 1.86 and 1.88, and `instability` 0.3.11 or newer plus darling 0.23/0.24 require Rust 1.88. Cargo.lock holds `idna_adapter` at 1.2.0 (icu 1.5 subtree) and `instability` at 0.3.10 (darling 0.20.11), which build on 1.85. See DECISIONS.md, 2026-12-31, M2 and M3 transitive pin entries. Revisit only with a deliberate toolchain decision.

Binary sizes (MASTER.md, Binary size): M3 release binary 621,104 bytes on Linux. That binary links the TUI shell but still does not link the HTTP client, because no endpoint calls it yet. A temporary linked probe in M2 measured 1,743,304 bytes with the client called. The first full size including HTTP, and the Windows size, are recorded in M7.

## Notes for next session

- Read AGENTS.md, then HANDOFF.md, then MASTER.md, then DECISIONS.md.
- Work on M4 only. Recheck the API version (currently pinned at 13) first.
- Remote: origin is https://github.com/ianthella/nstui.git with no credential. Never put a token in a URL or in the repository, including the clone URL (this mistake was repeated and scrubbed in M1, M2, and M3, see DECISIONS.md). If a clone ever embeds one, reset the remote URL immediately and grep .git/config to confirm. To push, use `GIT_ASKPASS` with a helper that prints the `GITHUB_TOKEN` environment variable for password prompts. Source the token from /home/user/uploads/ghToken.env.txt into the command environment only. The file is mode 600. Delete the helper after use.
- Sandbox builds are slow: /home/user is a JuiceFS FUSE mount and linking test binaries can take minutes in disk sleep. Run long cargo commands as managed background processes and poll them, instead of blocking shell calls that time out and lose output. Running already linked test binaries directly is a valid interim check, but rerun the full suite after the last source change before recording results.
- The sandbox has no rustfmt or clippy in the Debian toolchain. Install a full rustup Rust 1.85.1 toolchain outside the repository to run the format and lint gate locally (as in M2 and M3), and remove the toolchain directories at the end of the session.
- Terminal restore in M3 is a panic hook plus a drop guard, because the release profile uses panic = "abort". Do not remove the hook when editing `src/ui/terminal.rs`.
- Do not run `Client::execute` on the event loop thread in M4. Use a worker thread, the `App::begin_wait` cancellation flag, and `App::finish_wait` on completion (see Next milestone).
- The config file rejects secret keys by design. Do not add a password, pin, or autologin key to it. Authenticated persistence needs the M4 secure-store decision first.
- Do not automate actions prohibited by the official docs or the Script Rules. Prohibited through HTML: creating a nation, answering or dismissing an issue, sending a telegram. Restricted actions are manual only, one request at a time.
- Respect the official API rate limit from response headers. Do not hardcode 50 requests per 30 seconds. The M2 limiter reads RateLimit-* headers and honors Retry-After.
- POST requests are never retried automatically by the M2 client (see DECISIONS.md). Endpoint code in M4 must keep that property for private commands.
- Research captures matching .research* are gitignored. Record findings in MASTER.md and DECISIONS.md instead of committing captures.
