# Handoff

## Status

M0, M1, M2, M3, M4.1, M4.2, M4.3, and M4.3a are complete. M4 (official endpoints) is in progress and split into items in MASTER.md. M4.4 (public WA shards) is the next item.

- M4.1: the public, unauthenticated read foundation in `src/api/official/`: validated shard scopes and lists (`query`), RegionName, the `a=version` parser (`version`), the public nation summary parser for NAME and REGION (`nation`), a flat XML reader (`xml`), and typed parse errors (`error`).
- M4.2: worker plumbing. `src/worker` runs each job on its own thread with a `WaitId`, a `CancellationToken`, and a typed completion channel. `Client::execute_cancellable` checks the token before each attempt and during waits, in 50 ms slices, and returns `HttpError::Cancelled`. `App::begin_wait` returns a `WaitHandle` and `App::finish_wait(WaitId)` ignores stale completions. One real job shipped then: `v` checks `a=version` on a worker thread through a shared `OfficialClient` and reports in the footer.
- M4.3: public region and world shard parsers and fixtures. `region` parses RegionSummary (name, delegate, factbook, flag, embassies, officers, tags) and region or world happenings. `world` parses WorldSummary (numnations, numregions, newnations, featuredregion, lasteventid) and the regionsbytag list. `query` gained typed shard parameters (`ShardSpec`), so `regionsbytag;tags=...` and `happenings;limit=...` can be requested. `xml` reads repeated elements, one level of nesting, attributes, CDATA, and numeric character references.
- M4.3a: Region and World screens with a typed worker payload. `jobs::OfficialPayload` carries a status line, a `RegionSummary`, or a `WorldSummary`; `region_job` and `world_job` load each screen with one public request through the shared client and the M4.3 parsers, and `apply_completion` stores the summary in the app. Region selection is decided: type a name in the Region screen (`e` edits in place, Ctrl+U clears, Enter loads, Esc cancels entry), `r` or Enter reloads, and `g` on the World screen opens the featured region. The live smoke check also fixed two parser shapes the fixtures missed: officer ORDER is signed, and DELEGATE 0 means no WA delegate.

No Nation, WA, Settings-data, or authenticated screens exist yet. Happenings and regionsbytag still have no screen. No authenticated call has been made. The update prompt still only saves the preference (checks ship in M6).

## Last session

2027-01-01, M4.3a only. Read AGENTS.md, HANDOFF.md, MASTER.md, and DECISIONS.md in order. Verified CI green on the M4.3 handoff commit `b5f2a78` (run 53063695755) through the GitHub API before changing code. The clone put the token in the remote URL again; `origin` was reset to the clean public URL and verified with a grep of `.git/config` the same minute (DECISIONS.md). Reinstalled a sandbox-local rustup 1.85.1 toolchain with rustfmt and clippy outside the repository, because the M4.3 session removed it. Implemented `OfficialPayload`, `region_job`, and `world_job` in `jobs.rs`; loaded region and world state, the region name input, and the load and featured-jump actions in `app`; the Region and World screens, the edit-mode key translation, and the payload completion path in `ui`; and the signed-order and zero-delegate parser fixes in `region.rs`. Added `tests/region_world_screens.rs`. Added no dependencies. Format check, clippy with `-D warnings`, and `cargo test --locked` pass (see Build and test). A first live pseudo-terminal smoke run failed on the featured region and forced the parser fixes; the second run passed end to end (see DECISIONS.md). Did not start M4.4.

## Next milestone

M4.4: Public WA shards (wa=0 to 3). Confirm the council id mapping live before parsing. Follow the M4.3 pattern if the item needs a split (parsers and fixtures first, screens in a follow-up item of their own), and record any split in MASTER.md and DECISIONS.md.

After M4.4: M4.5 (public Trading Cards shards). M4.6 (secure-store decision) gates every authenticated call. Do not skip it.

## In progress

Nothing.

## Blockers

None that stop M4.4.

## Open questions

- License: not chosen (MASTER.md, Open). The user must choose. No LICENSE file exists.
- No authenticated NationStates session has been available. Login-gated form fields (region control, settings, telegrams, change region, UN status) are unverified. Internal endpoint rate limits are unpublished. No authenticated live API call has been made.
- Credential persistence: in-memory only (DECISIONS.md). Storing X-Pin or autologin on disk needs the secure-store decision (M4.6) before any authenticated call ships. Candidate: Windows Credential Manager through an established crate.
- The user's nation is not configured in this sandbox, so the User-Agent has no nation segment. Ask the user for the nation name before any nation-specific live check. Do not invent one (DECISIONS.md, placeholder nation entry). Region browsing does not need it: the Region screen target is typed by the user or taken from the World featured region (M4.3a decision).
- Disk caching: deferred. A cache key derivation belongs with the M4 endpoint work. The in-memory cache is shared across jobs through `OfficialClient`.
- SSE streaming (M4.8): not in the M2 transport, which is request and response only.
- WA council id mapping (M4.4): MASTER.md lists wa=3 GA, wa=2 SC, wa=1 Legacy, wa=0 cross-council lookup. Confirm live before parsing.
- Scrolling: the shell has no scroll state, so long screen bodies (a factbook, officer and embassy lists, later happenings) are clipped by the pane. A scroll decision belongs with the first screen that needs it.
- Action pinning: CI pins actions to major tags. Full commit SHA pinning is a candidate for M8.
- Toolchain pin: ratatui 0.30.x and the newest transitive crates need Rust 1.86 or 1.88. Raising the Rust 1.85.1 pin is an M8 decision (see the lock warning below).
- Request queueing: the shell runs one request at a time by design (DECISIONS.md, M4.2 wait ids). Each M4.3a screen loads with one request, so the single-wait rule is enough. If a later screen needs several requests (for example region happenings beside the summary), decide between sequential jobs on one wait and a queue first; do not widen to concurrent jobs without deciding how the footer and the token are shared.

## Build and test

Toolchain: Rust 1.85.1 (CI pin). Use `--locked` everywhere. Cargo.lock is committed.

- Build: `cargo build --locked`
- Run: `cargo run --locked -- --version`
- Test: `cargo test --locked`
- Release build: `cargo build --release --locked`
- Format check: `cargo fmt --all -- --check`
- Lint (warnings are errors): `cargo clippy --all-targets --locked -- -D warnings`
- Manual live smoke check (never in CI): `NSTUI_LIVE_NATION=testlandia cargo test --locked --test http_client live_ -- --ignored`
- Manual shell smoke check (never in CI): run the built binary in a real terminal, or under a PTY sized at least 80 by 24 (a 0 by 0 pty correctly shows "Terminal too small."). Press `n` at the first-launch prompt and confirm the config file gains `updates_enabled=false`. Press `4` (World), then `r`, and confirm the counts and featured region render and the footer reports the world load. Press `g` and confirm the featured region loads on the Region screen. Press `e`, Ctrl+U, type `the north pacific`, and press Enter; confirm the region renders. Press `v` and confirm the footer shows the API version (this makes one live `a=version` request). Press `q` and confirm exit 0. Esc at the prompt must create no config file.

CI run 53142689311 on `main` for the M4.3a code commit `8680b38` completed with success (checkout, toolchain 1.85.1, cache, format check, clippy, and tests). The default branch is `main`; push `git push origin HEAD:main` (see DECISIONS.md, M4.3 push entry).

Local status on 2027-01-01 (M4.3a), on the committed tree with Rust 1.85.1: `cargo fmt --all -- --check` passes, `cargo clippy --all-targets --locked -- -D warnings` passes (exit 0), and `cargo test --locked` passes with 138 lib unit tests, 1 binary test, 11 http_client tests (1 ignored live test), 5 official_endpoints tests, 5 official_shards tests, 6 region_world_screens tests, 2 tui_shell tests, 6 worker_plumbing tests, and 0 doc tests. The ignored live test was not rerun.

Local format and lint setup (sandbox only, not part of the repo): the system Debian toolchain has no rustfmt or clippy. Install a minimal rustup 1.85.1 toolchain with `RUSTUP_HOME=/home/user/.rustup-nstui` and `CARGO_HOME=/home/user/.cargo-nstui` (outside the repository), with `-c rustfmt -c clippy`, then put its bin directory first on PATH. Remove those directories at the end of the session.

Long builds: run them as managed background processes with output written to a log file (`cargo ... > log 2>&1; echo EXIT=$? >> log`). A cold build took 22 minutes on this sandbox, and a test link took 10 to 30 minutes. Piping through `tail` hides progress. Keep the log files outside the repository.

Warning on dependency updates: do not run a blind `cargo update` on the Rust 1.85 pin. The newest `idna_adapter` (1.2.2) and icu 2.4 crates require Rust 1.86 and 1.88, and `instability` 0.3.11 or newer plus darling 0.23/0.24 require Rust 1.88. Cargo.lock holds `idna_adapter` at 1.2.0 (icu 1.5 subtree) and `instability` at 0.3.10 (darling 0.20.11), which build on 1.85. See DECISIONS.md, 2026-12-31, M2 and M3 transitive pin entries. Revisit only with a deliberate toolchain decision.

Binary sizes (MASTER.md, Binary size): M3 release binary 621,104 bytes on Linux. M4.1 to M4.3a are not releases and were not measured. The HTTP client has been linked into the binary since M4.2 through `ui::run`. The first full size including HTTP and the Windows size are recorded in M7.

## Notes for next session

- Read AGENTS.md, then HANDOFF.md, then MASTER.md, then DECISIONS.md.
- Work on M4.4 only. Do not start M4.5. Confirm the WA council id mapping live before writing parsers.
- Remote: origin is https://github.com/ianthella/nstui.git with no credential. Never put a token in a URL or in the repository, including the clone URL. This mistake has now happened in every session from M1 through M4.3a (see DECISIONS.md). The repository is public: clone with the plain public URL and authenticate only when pushing. If a clone ever embeds one, reset the remote URL immediately and grep .git/config to confirm.
- To push, use `GIT_ASKPASS` with a helper in /tmp that prints the `GITHUB_TOKEN` environment variable for the username and password prompts. Source the token from /home/user/uploads/ghToken.env.txt into the command environment only. Check the helper with `sh -n`, delete it after use, and grep `.git/config` for the token afterwards.
- Do not run `Client::execute` on the event loop thread. Use an `Effect` plus a worker job: `app.begin_wait(label)` gives a `WaitHandle`, `worker.spawn(handle.id(), handle.cancel().clone(), job)` starts it, and `ui::apply_completion` ends the wait. Screen loads follow the `start_region_job` and `start_world_job` pattern in `ui/mod.rs`. Workers must check the token between attempts; `execute_cancellable` already does this inside the client.
- One request at a time: the app refuses a second job while a wait is recorded. Keep the single-wait rule. If a screen needs several requests, decide the queue rule first (Open questions) instead of starting overlapping jobs.
- `OfficialClient` is shared and lazily built. Use `with_client` for every official request so the rate limiter and cache keep their state. Do not build a client per job.
- Jobs return `OfficialPayload` (`StatusLine`, `Region`, or `World`) from `src/api/official/jobs.rs`, and `apply_completion` stores summaries through `App::set_region` and `App::set_world`. A new screen payload variant follows the same path: payload in `jobs`, setter in `app`, store-and-report in `apply_completion`. Do not return `JobOutcome<OfficialPayload>` as a `Result` error value: clippy rejects its size, which is why `fetch_text` uses the small `FetchFailure` enum.
- Region input: `e` edits the current buffer in place, so typing a different name needs Ctrl+U first. While the input is open, `ui::region_edit_action_for_event` owns key translation and Esc reaches the app as `Back`, which cancels entry before it cancels a wait. Enter outside the input reloads the current Region or World screen.
- The User-Agent is `nstui/<version> (https://github.com/ianthella/nstui; nation: <name>)`, with the nation segment omitted until a nation is configured. Do not invent a nation name for live calls.
- Live data has shapes the fixtures missed before (signed officer ORDER, DELEGATE 0 for no delegate: see the M4.3a smoke entries in DECISIONS.md). Smoke any new screen against the live API under a PTY before declaring the item done, and expect the first featured or random target to exercise fields the fixture region did not.
- The config file rejects secret keys by design. Do not add a password, pin, or autologin key to it. Authenticated persistence needs the M4.6 secure-store decision first.
- Do not automate actions prohibited by the official docs or the Script Rules. Prohibited through HTML: creating a nation, answering or dismissing an issue, sending a telegram. Restricted actions are manual only, one request at a time.
- Respect the official API rate limit from response headers. Do not hardcode 50 requests per 30 seconds. The M2 limiter reads RateLimit-* headers and honors Retry-After.
- POST requests are never retried automatically by the M2 client (see DECISIONS.md). Endpoint code must keep that property for private commands.
- The XML reader in `src/api/official/xml.rs` handles flat shapes, repeated elements, one level of nesting, attributes, CDATA, and numeric character references. Any item that needs arbitrary nesting (WA, cards, dossier) must revisit the decision in DECISIONS.md before adding a parser crate.
- Terminal restore in M3 is a panic hook plus a drop guard, because the release profile uses panic = "abort". Do not remove the hook when editing `src/ui/terminal.rs`. `ui::run` calls `worker.shutdown()` before restoring, so no worker outlives the terminal.
- Research captures matching .research* are gitignored. Record findings in MASTER.md and DECISIONS.md instead of committing captures.
