# Handoff

## Status

M0 and M1 are complete. The API inventory is in MASTER.md. The project skeleton exists: Cargo project, module layout, lint and format config, release profile, and a Linux CI workflow. The binary supports `--version` and `-V` only. No API, HTTP, TUI, config, or update code exists yet.

## Last session

2026-12-31, M1 only. Read AGENTS.md, HANDOFF.md, MASTER.md, and DECISIONS.md. Created the Cargo project (edition 2021, rust-version 1.85, no dependencies), lint tables, release profile, rustfmt.toml, module stubs, tests/fixtures/.gitkeep, and .github/workflows/ci.yml. Ran cargo build, cargo test, and cargo build --release locally, all passing. Recorded the release binary size in MASTER.md. Checked off M1 in MASTER.md. Logged every decision and failed attempt in DECISIONS.md. Removed a token that a clone had written into .git/config. Did not start M2.

## Next milestone

M2: Core client. HTTP layer, User-Agent, rate limiter, backoff, caching, typed errors, fixture-based tests. See MASTER.md.

Before starting M2, confirm the first CI run on push is green (see Blockers). Recheck the official API version (currently 13) and the User-Agent format rule, as MASTER.md asks.

## In progress

Nothing.

## Blockers

None that stop M2.

Open verification item: rustfmt and clippy cannot run in this sandbox (see DECISIONS.md, 2026-12-31, "rustfmt and clippy from the static dist tarballs"). The format check and clippy are configured in CI (.github/workflows/ci.yml) and run on push. Their results are unverified until the first CI run. The next session must check that run first. If it fails on format or clippy, fix the failures before any M2 work.

## Open questions

- License: not chosen (MASTER.md, Open). The user must choose. No LICENSE file exists.
- Whether GitHub Actions is enabled for ianthella/nstui and whether the first push run passed. M1 did not confirm this.
- No authenticated NationStates session was available in M0 or M1. Login-gated form fields (region control, settings, telegrams, change region, UN status) are unverified. Internal endpoint rate limits are unpublished.
- Exact User-Agent string format is set in M2. It must identify nstui and the using nation.
- Credential storage for X-Pin and autologin is decided in M2 and logged then. Passwords and PINs are not stored in the config file.
- Action pinning: CI pins actions to major tags. Full commit SHA pinning is a candidate for M8.

## Build and test

Toolchain: Rust 1.85.1 (CI pin). Locally the sandbox has rustc and cargo 1.85.1 from Debian.

- Build: `cargo build --locked`
- Run: `cargo run --locked -- --version`
- Test: `cargo test --locked`
- Release build: `cargo build --release --locked`
- Format check (CI): `cargo fmt --all -- --check`
- Lint (CI, warnings are errors): `cargo clippy --all-targets --locked -- -D warnings`

Local status on 2026-12-31: build, test, and release build pass with no warnings. Format check and clippy are not run locally (see Blockers).

Cargo.lock is committed. Use --locked everywhere. A missing or stale lock file must fail the build.

## Notes for next session

- Read AGENTS.md, then HANDOFF.md, then MASTER.md, then DECISIONS.md.
- Work on M2 only.
- Remote: origin is https://github.com/ianthella/nstui.git with no credential. Never put a token in a URL or in the repository. To push, use `GIT_ASKPASS` with a helper that prints the `GITHUB_TOKEN` environment variable. Source the token from /home/user/uploads/ghToken.env.txt into the command environment only. The file is mode 600.
- Panic hook requirement for M3: the release profile uses panic = "abort", so drop guards do not run on panic. The terminal restore in M3 must be installed as a panic hook.
- Do not automate actions prohibited by the official docs or the Script Rules. Prohibited through HTML: creating a nation, answering or dismissing an issue, sending a telegram. Restricted actions are manual only, one request at a time.
- Respect the official API rate limit from response headers. Do not hardcode 50 requests per 30 seconds.
- Research captures matching .research* are gitignored. Record findings in MASTER.md and DECISIONS.md instead of committing captures.
