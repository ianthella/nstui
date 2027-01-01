# Handoff

## Status

M0, M1, M2, M3, M4.1, M4.2, and M4.3 are complete. M4 (official endpoints) is in progress and split into items in MASTER.md. M4.3a (Region and World screens) is the next item.

- M4.1: the public, unauthenticated read foundation in `src/api/official/`: validated shard scopes and lists (`query`), RegionName, the `a=version` parser (`version`), the public nation summary parser for NAME and REGION (`nation`), a flat XML reader (`xml`), and typed parse errors (`error`).
- M4.2: worker plumbing. `src/worker` runs each job on its own thread with a `WaitId`, a `CancellationToken`, and a typed completion channel. `Client::execute_cancellable` checks the token before each attempt and during waits, in 50 ms slices, and returns `HttpError::Cancelled`. `App::begin_wait` returns a `WaitHandle` and `App::finish_wait(WaitId)` ignores stale completions. One real job ships: `v` checks `a=version` on a worker thread through a shared `OfficialClient` and reports in the footer.
- M4.3: public region and world shard parsers and fixtures. `region` parses RegionSummary (name, delegate, factbook, flag, embassies, officers, tags) and region or world happenings. `world` parses WorldSummary (numnations, numregions, newnations, featuredregion, lasteventid) and the regionsbytag list. `query` gained typed shard parameters (`ShardSpec`), so `regionsbytag;tags=...` and `happenings;limit=...` can be requested. `xml` reads repeated elements, one level of nesting, attributes, CDATA, and numeric character references. Four fixtures, unit tests, and `tests/official_shards.rs`. No screen consumes the parsers yet.

No endpoint screens exist yet. No authenticated call has been made. The update prompt still only saves the preference (checks ship in M6).

## Last session

2026-12-31, M4.3 only. Read AGENTS.md, HANDOFF.md, MASTER.md, and DECISIONS.md in order. The clone put the token in the remote URL again (fifth time); `origin` was reset and verified clean the same minute (DECISIONS.md). Reinstalled a sandbox-local rustup 1.85.1 toolchain with rustfmt and clippy outside the repository, because the M4.2 session removed it. Implemented `region.rs`, `world.rs`, the `xml.rs` reader extension, and `ShardSpec` in `query.rs`. Added four fixtures and `tests/official_shards.rs`. Added no dependencies. Format check, clippy with `-D warnings`, and `cargo test --locked` pass (see Build and test). Did not start M4.3a.

## Next milestone

M4.3a: Region and World screens with a typed worker payload. `Worker<T>` gets a payload enum (status line, region data, world data), the Region and World screens render it, and a decision is needed on which region the Region screen loads and how the user chooses one. The M4.3 parsers and `ShardSpec` are the input.

After M4.3a: M4.4 (public WA shards). M4.6 (secure-store decision) gates every authenticated call. Do not skip it.

## In progress

Nothing.

## Blockers

None that stop M4.3a.

## Open questions

- License: not chosen (MASTER.md, Open). The user must choose. No LICENSE file exists.
- No authenticated NationStates session has been available. Login-gated form fields (region control, settings, telegrams, change region, UN status) are unverified. Internal endpoint rate limits are unpublished. No authenticated live API call has been made.
- Credential persistence: in-memory only (DECISIONS.md). Storing X-Pin or autologin on disk needs the secure-store decision (M4.6) before any authenticated call ships. Candidate: Windows Credential Manager through an established crate.
- The user's nation is not configured in this sandbox. The config file has no nation key yet, so the User-Agent has no nation segment. Ask the user for the nation name before any nation-specific live check. Do not invent one (DECISIONS.md, placeholder nation entry).
- Disk caching: deferred. A cache key derivation belongs with the M4 endpoint work. The in-memory cache is now shared across jobs through `OfficialClient`.
- SSE streaming (M4.8): not in the M2 transport, which is request and response only.
- WA council id mapping (M4.4): MASTER.md lists wa=3 GA, wa=2 SC, wa=1 Legacy, wa=0 cross-council lookup. Confirm live before parsing.
- Action pinning: CI pins actions to major tags. Full commit SHA pinning is a candidate for M8.
- Toolchain pin: ratatui 0.30.x and the newest transitive crates need Rust 1.86 or 1.88. Raising the Rust 1.85.1 pin is an M8 decision (see the lock warning below).
- Request queueing: the shell runs one request at a time by design (DECISIONS.md, M4.2 wait ids). M4.3a needs one request per screen, so the single-wait rule is enough. If a later screen needs several requests, decide between sequential jobs on one wait and a queue; do not widen to concurrent jobs without deciding how the footer and the token are shared.
- Region screen input: which region does the Region screen load? Candidates: the configured nation's region, a region name typed by the user, or a region picked from the World screen. Decide in M4.3a and record it.

## Build and test

Toolchain: Rust 1.85.1 (CI pin). Use `--locked` everywhere. Cargo.lock is committed.

- Build: `cargo build --locked`
- Run: `cargo run --locked -- --version`
- Test: `cargo test --locked`
- Release build: `cargo build --release --locked`
- Format check: `cargo fmt --all -- --check`
- Lint (warnings are errors): `cargo clippy --all-targets --locked -- -D warnings`
- Manual live smoke check (never in CI): `NSTUI_LIVE_NATION=testlandia cargo test --locked --test http_client live_ -- --ignored`
- Manual shell smoke check (never in CI): run the built binary in a real terminal, or under a PTY. Press `n` at the first-launch prompt and confirm the config file gains `updates_enabled=false`; press `v` and confirm the footer shows the API version (this makes one live `a=version` request); press `v` again and press Esc during the wait and confirm the footer says "Cancelling." and then "Cancelled."; press `q` and confirm exit 0. Esc at the prompt must create no config file.

CI run 53063357001 on `main` for the M4.3 code commit `386882b` completed with success (checkout, toolchain 1.85.1, cache, format check, clippy, and tests). The default branch is `main`; push `git push origin HEAD:main` (see DECISIONS.md, M4.3 push entry).

Local status on 2026-12-31 (M4.3), on the committed tree with Rust 1.85.1: `cargo fmt --all -- --check` passes, `cargo clippy --all-targets --locked -- -D warnings` passes (exit 0), and `cargo test --locked` passes with 124 lib unit tests, 1 binary test, 11 http_client tests (1 ignored live test), 5 official_endpoints tests, 5 official_shards tests, 2 tui_shell tests, 6 worker_plumbing tests, and 0 doc tests. The ignored live test was not rerun.

Local format and lint setup (sandbox only, not part of the repo): the system Debian toolchain has no rustfmt or clippy. Install a minimal rustup 1.85.1 toolchain with `RUSTUP_HOME=/home/user/.rustup-nstui` and `CARGO_HOME=/home/user/.cargo-nstui` (outside the repository), with `-c rustfmt -c clippy`, then put its bin directory first on PATH. Remove those directories at the end of the session.

Long builds: run them as managed background processes with output written to a log file (`cargo ... > log 2>&1; echo EXIT=$? >> log`). A cold build took 22 minutes on this sandbox, and a test link took 10 to 30 minutes. Piping through `tail` hides progress.

Warning on dependency updates: do not run a blind `cargo update` on the Rust 1.85 pin. The newest `idna_adapter` (1.2.2) and icu 2.4 crates require Rust 1.86 and 1.88, and `instability` 0.3.11 or newer plus darling 0.23/0.24 require Rust 1.88. Cargo.lock holds `idna_adapter` at 1.2.0 (icu 1.5 subtree) and `instability` at 0.3.10 (darling 0.20.11), which build on 1.85. See DECISIONS.md, 2026-12-31, M2 and M3 transitive pin entries. Revisit only with a deliberate toolchain decision.

Binary sizes (MASTER.md, Binary size): M3 release binary 621,104 bytes on Linux. M4.1, M4.2, and M4.3 are not releases and were not measured. M4.2 links the HTTP client into the binary through `ui::run`, so the next release measurement will be the first one that includes it; expect it to rise toward the M2 probe figure of 1,743,304 bytes. The first full size including HTTP and the Windows size are recorded in M7.

## Notes for next session

- Read AGENTS.md, then HANDOFF.md, then MASTER.md, then DECISIONS.md.
- Work on M4.3a only. Do not start M4.4.
- Remote: origin is https://github.com/ianthella/nstui.git with no credential. Never put a token in a URL or in the repository, including the clone URL. This mistake has now happened in M1, M2, M3, M4.1, M4.2, and M4.3 (see DECISIONS.md). Clone with the plain public URL. If a clone ever embeds one, reset the remote URL immediately and grep .git/config to confirm.
- To push, use `GIT_ASKPASS` with a helper in /tmp that prints the `GITHUB_TOKEN` environment variable for the username and password prompts. Source the token from /home/user/uploads/ghToken.env.txt into the command environment only. Check the helper with `sh -n`, delete it after use, and grep `.git/config` for the token afterwards.
- Do not run `Client::execute` on the event loop thread. Use `Effect` plus a worker job: `app.begin_wait(label)` gives a `WaitHandle`, `worker.spawn(handle.id(), handle.cancel().clone(), job)` starts it, and `ui::apply_completion` ends the wait. Workers must check the token between attempts; `execute_cancellable` already does this inside the client.
- One request at a time: the app refuses a second job while a wait is recorded. M4.3a needs one request per screen, so keep the single-wait rule. If a screen needs several requests, decide the queue rule first (HANDOFF Open questions) instead of starting overlapping jobs.
- `OfficialClient` is shared and lazily built. Use `with_client` for every official request so the rate limiter and cache keep their state. Do not build a client per job.
- The M4.3 parsers have no caller yet. M4.3a adds the typed payload and screens. The payload enum should carry `RegionSummary`, `WorldSummary`, and the status line, and `jobs.rs` should gain region and world jobs that call `with_client` and parse with the new parsers.
- The User-Agent is `nstui/<version> (https://github.com/ianthella/nstui; nation: <name>)`, with the nation segment omitted until a nation is configured. Do not invent a nation name for live calls.
- The config file rejects secret keys by design. Do not add a password, pin, or autologin key to it. Authenticated persistence needs the M4.6 secure-store decision first.
- Do not automate actions prohibited by the official docs or the Script Rules. Prohibited through HTML: creating a nation, answering or dismissing an issue, sending a telegram. Restricted actions are manual only, one request at a time.
- Respect the official API rate limit from response headers. Do not hardcode 50 requests per 30 seconds. The M2 limiter reads RateLimit-* headers and honors Retry-After.
- POST requests are never retried automatically by the M2 client (see DECISIONS.md). Endpoint code must keep that property for private commands.
- The XML reader in `src/api/official/xml.rs` handles flat shapes, repeated elements, one level of nesting, attributes, CDATA, and numeric character references. Any item that needs arbitrary nesting (WA, cards, dossier) must revisit the decision in DECISIONS.md before adding a parser crate.
- Terminal restore in M3 is a panic hook plus a drop guard, because the release profile uses panic = "abort". Do not remove the hook when editing `src/ui/terminal.rs`. `ui::run` calls `worker.shutdown()` before restoring, so no worker outlives the terminal.
- Research captures matching .research* are gitignored. Record findings in MASTER.md and DECISIONS.md instead of committing captures.
