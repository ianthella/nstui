# Handoff

## Status

M0, M1, M2, and M3 are complete. M4 (official endpoints) is in progress and split into ten items in MASTER.md. M4.1 is complete: the public, unauthenticated read foundation in `src/api/official/`. It has validated shard scopes and lists (`query`), RegionName, the `a=version` parser (`version`), the public nation summary parser for NAME and REGION (`nation`), a flat XML reader (`xml`), and typed parse errors (`error`). The shell still makes no endpoint calls. The update prompt still only saves the preference (checks ship in M6).

## Last session

2026-12-31, M4.1 only. Read AGENTS.md, HANDOFF.md, MASTER.md, and DECISIONS.md in order. The token from the uploaded env file was used for the clone. It was found inside .git/config afterwards, and origin was reset and verified clean (DECISIONS.md, third clone entry). Live `a=version` returned 13 (pin unchanged). Split M4 into ten items in MASTER.md and recorded the split. Implemented M4.1 with fixture-backed unit and integration tests (`tests/official_endpoints.rs`). Added no dependencies. Installed a sandbox-local rustup 1.85.1 toolchain with rustfmt and clippy outside the repository for the format and lint gate. Format check, clippy with `-D warnings`, and `cargo test --locked` all pass. Did not start M4.2.

## Next milestone

M4.2: Worker plumbing. Run official requests on a worker thread, pass the M3 cancellation flag from `App::begin_wait`, and call `App::finish_wait` when the worker reports completion. No endpoint screens yet. Rules for this item are in the M3 event loop decision and in "Notes for next session" below.

After M4.2, M4.3 (public region and world shards) is next. M4.6 (secure-store decision) gates every authenticated call. Do not skip it.

## In progress

Nothing.

## Blockers

None that stop M4.2.

## Open questions

- License: not chosen (MASTER.md, Open). The user must choose. No LICENSE file exists.
- No authenticated NationStates session has been available. Login-gated form fields (region control, settings, telegrams, change region, UN status) are unverified. Internal endpoint rate limits are unpublished. No authenticated live API call has been made.
- Credential persistence: in-memory only (DECISIONS.md). Storing X-Pin or autologin on disk needs the secure-store decision (M4.6) before any authenticated call ships. Candidate: Windows Credential Manager through an established crate.
- The user's nation is not configured in this sandbox. The config file has no nation key yet, so the User-Agent has no nation segment. Ask the user for the nation name before any nation-specific live check. Do not invent one (DECISIONS.md, placeholder nation entry).
- Disk caching: deferred. A cache key derivation belongs with the M4 endpoint work.
- SSE streaming (M4.8): not in the M2 transport, which is request and response only.
- WA council id mapping (M4.4): MASTER.md lists wa=3 GA, wa=2 SC, wa=1 Legacy, wa=0 cross-council lookup. Confirm live before parsing.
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

CI run 53024641032 on the M4.1 code commit 0e8c8e6 passed every step (format check, clippy with `-D warnings`, and tests on the pinned Rust 1.85.1 toolchain).

Local status on 2026-12-31 (M4.1): format check, clippy with `-D warnings`, and `cargo test --locked` pass on Rust 1.85.1 (72 unit tests, 1 binary test, 11 http_client tests with 1 ignored live test, 5 official_endpoints tests, 2 tui_shell tests). The ignored live test was not rerun.

Local format and lint setup (sandbox only, not part of the repo): the system Debian toolchain has no rustfmt or clippy. Install a minimal rustup 1.85.1 toolchain with `RUSTUP_HOME` and `CARGO_HOME` set to directories outside the repository, with `-c rustfmt -c clippy`, then put its bin directory first on PATH. Remove those directories at the end of the session.

Long builds: run them as managed background processes with output written to a log file (`cargo ... > log 2>&1; echo EXIT=$? >> log`). A cold build takes 13 to 20 minutes on this sandbox. Piping through `tail` hides progress.

Warning on dependency updates: do not run a blind `cargo update` on the Rust 1.85 pin. The newest `idna_adapter` (1.2.2) and icu 2.4 crates require Rust 1.86 and 1.88, and `instability` 0.3.11 or newer plus darling 0.23/0.24 require Rust 1.88. Cargo.lock holds `idna_adapter` at 1.2.0 (icu 1.5 subtree) and `instability` at 0.3.10 (darling 0.20.11), which build on 1.85. See DECISIONS.md, 2026-12-31, M2 and M3 transitive pin entries. Revisit only with a deliberate toolchain decision.

Binary sizes (MASTER.md, Binary size): M3 release binary 621,104 bytes on Linux. M4.1 did not change the release build measurement (not a release). The first full size including HTTP and the official endpoints, and the Windows size, are recorded in M7.

## Notes for next session

- Read AGENTS.md, then HANDOFF.md, then MASTER.md, then DECISIONS.md.
- Work on M4.2 only. Do not start M4.3.
- Remote: origin is https://github.com/ianthella/nstui.git with no credential. Never put a token in a URL or in the repository, including the clone URL. This mistake has now happened in M1, M2, M3, and M4 (see DECISIONS.md). Clone without a token where possible. If a clone ever embeds one, reset the remote URL immediately and grep .git/config to confirm.
- To push, use `GIT_ASKPASS` with a helper in /tmp that prints the `GITHUB_TOKEN` environment variable for the username and password prompts. Source the token from /home/user/uploads/ghToken.env.txt into the command environment only. The file is mode 600. Check the helper with `sh -n`, delete it after use, and grep `.git/config` for the token afterwards.
- Do not run `Client::execute` on the event loop thread. Use a worker thread, the `App::begin_wait` cancellation flag, and `App::finish_wait` on completion (M4.2). Workers must check the flag between attempts.
- The User-Agent is `nstui/<version> (https://github.com/ianthella/nstui; nation: <name>)`, with the nation segment omitted until a nation is configured. Do not invent a nation name for live calls.
- The config file rejects secret keys by design. Do not add a password, pin, or autologin key to it. Authenticated persistence needs the M4.6 secure-store decision first.
- Do not automate actions prohibited by the official docs or the Script Rules. Prohibited through HTML: creating a nation, answering or dismissing an issue, sending a telegram. Restricted actions are manual only, one request at a time.
- Respect the official API rate limit from response headers. Do not hardcode 50 requests per 30 seconds. The M2 limiter reads RateLimit-* headers and honors Retry-After.
- POST requests are never retried automatically by the M2 client (see DECISIONS.md). Endpoint code must keep that property for private commands.
- The XML reader in `src/api/official/xml.rs` handles only flat shapes. Any item that needs nesting (WA, cards, dossier) must revisit the decision in DECISIONS.md before adding a parser crate.
- Terminal restore in M3 is a panic hook plus a drop guard, because the release profile uses panic = "abort". Do not remove the hook when editing `src/ui/terminal.rs`.
- Research captures matching .research* are gitignored. Record findings in MASTER.md and DECISIONS.md instead of committing captures.
