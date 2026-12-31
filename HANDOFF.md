# Handoff

## Status

M0, M1, and M2 are complete. M2 adds the core HTTP client in `src/http/`: a synchronous ureq transport behind a `Transport` trait, the informative User-Agent, header-driven rate limiting, backoff on 429 and server errors, a bounded in-memory GET cache with conditional revalidation, API version pinning (v13), authentication header helpers held in memory only, typed errors, and fixture-based tests. The binary still handles `--version` and `-V` only. No endpoint modules, TUI, config, or update code exists yet. A library crate (`src/lib.rs`) now exposes the modules for tests and later milestones.

## Last session

2026-12-31, M2 only. Read AGENTS.md, HANDOFF.md, MASTER.md, and DECISIONS.md in order. Before coding, confirmed CI run 52994492159 on commit 7333389 was green and rechecked the live API: `a=version` returned 13 and `a=useragent` echoed the sent User-Agent, with the 50 per 30 second rate limit headers unchanged. Implemented the `src/http/` modules, one new dependency (ureq 2.12.1, tls feature only), and `tests/http_client.rs` with four recorded fixtures. Ran format check, clippy with warnings as errors, the full test suite (42 passed, 1 ignored live test), a manual live smoke test through the production transport, and a release build. Recorded the release and probe binary sizes in MASTER.md. Checked off M2 in MASTER.md. Logged every decision and failed attempt in DECISIONS.md. Did not start M3.

## Next milestone

M3: TUI shell. Terminal setup and restore, event loop, mouse, colors, navigation, config file, first-launch prompt for updates. See MASTER.md.

One M3 design point from M2: `Client::execute` is synchronous and sleeps while waiting out rate limits or backoff. The M3 event loop must decide how those waits are presented and whether they can be cancelled, without blocking input handling for long server delays.

## In progress

Nothing.

## Blockers

None that stop M3.

Format and lint gate: verified locally in M2 with a full rustup Rust 1.85.1 toolchain (see DECISIONS.md), and CI runs the same checks on every push. CI run 53000305666 on the M2 code commit 5e0540b passed all steps. Check the CI result after every push.

## Open questions

- License: not chosen (MASTER.md, Open). The user must choose. No LICENSE file exists.
- No authenticated NationStates session was available in M0, M1, or M2. Login-gated form fields (region control, settings, telegrams, change region, UN status) are unverified. Internal endpoint rate limits are unpublished. No authenticated live API call has been made yet.
- Credential persistence: M2 decided in-memory only (DECISIONS.md). Storing X-Pin or autologin on disk needs a secure store decision in M3 or M4 (candidate: Windows Credential Manager through an established crate) before any authenticated call ships.
- Disk caching: deferred from M2. The in-memory cache covers freshness and conditional revalidation. An on-disk cache needs a stable key derivation decided with the M3 cache location.
- SSE streaming (`/api/(bucket)+...`) is not in the M2 transport, which is request and response only. It belongs with the endpoint work in M4.
- Action pinning: CI pins actions to major tags. Full commit SHA pinning is a candidate for M8.

## Build and test

Toolchain: Rust 1.85.1 (CI pin). Use `--locked` everywhere. Cargo.lock is committed.

- Build: `cargo build --locked`
- Run: `cargo run --locked -- --version`
- Test: `cargo test --locked`
- Release build: `cargo build --release --locked`
- Format check: `cargo fmt --all -- --check`
- Lint (warnings are errors): `cargo clippy --all-targets --locked -- -D warnings`
- Manual live smoke check (never in CI): `NSTUI_LIVE_NATION=testlandia cargo test --locked --test http_client live_ -- --ignored`

Local status on 2026-12-31: format check, clippy, tests (42 passed, 1 ignored), live smoke check, and release build all pass. The ignored live test passed manually through the production ureq transport.

Warning on dependency updates: do not run a blind `cargo update` on the Rust 1.85 pin. The newest `idna_adapter` (1.2.2) and icu 2.4 crates require Rust 1.86 and 1.88. Cargo.lock holds `idna_adapter` at 1.2.0 (icu 1.5 subtree), which builds on 1.85. See DECISIONS.md, 2026-12-31, M2 transitive pin entry. Revisit only with a deliberate toolchain decision.

Binary sizes (MASTER.md, Binary size): M2 release binary 321,944 bytes on Linux. That binary still handles only `--version`, so HTTP code is not linked into it. A temporary linked probe measured 1,743,304 bytes and was removed. First linked application size and Windows size are recorded in M7.

## Notes for next session

- Read AGENTS.md, then HANDOFF.md, then MASTER.md, then DECISIONS.md.
- Work on M3 only.
- Remote: origin is https://github.com/ianthella/nstui.git with no credential. Never put a token in a URL or in the repository, including the clone URL (this mistake was repeated and scrubbed in M2, see DECISIONS.md). To push, use `GIT_ASKPASS` with a helper that prints the `GITHUB_TOKEN` environment variable for password prompts. Source the token from /home/user/uploads/ghToken.env.txt into the command environment only. The file is mode 600. Delete the helper after use.
- Panic hook requirement for M3: the release profile uses panic = "abort", so drop guards do not run on panic. The terminal restore in M3 must be installed as a panic hook.
- Do not automate actions prohibited by the official docs or the Script Rules. Prohibited through HTML: creating a nation, answering or dismissing an issue, sending a telegram. Restricted actions are manual only, one request at a time.
- Respect the official API rate limit from response headers. Do not hardcode 50 requests per 30 seconds. The M2 limiter reads RateLimit-* headers and honors Retry-After.
- POST requests are never retried automatically by the M2 client (see DECISIONS.md). Endpoint code in M4 must keep that property for private commands.
- Recheck the API version (currently pinned at 13) before M4.
- Research captures matching .research* are gitignored. Record findings in MASTER.md and DECISIONS.md instead of committing captures.
