# Decisions

Append-only log. Each entry has a date, the decision, alternatives considered, the reason, and the outcome. Failed attempts are recorded so later sessions can skip the same dead ends.

## 2026-12-31: Source hierarchy and endpoint classification for M0

Decision: Use the official API documentation as the authority for official endpoints. Use live NationStates HTML and first-party JavaScript as the authority for site and internal endpoints. Treat community pages, forum posts, and third-party tool source as discovery leads only until confirmed against the live site.
Decision: Classify endpoints as follows. Official means documented by NationStates as an API, including api.cgi shards and commands, the SSE endpoints, the Telegrams API, the Verification API, and the daily dumps. Unofficial means browser-facing site pages and forms that are not documented as an API. Internal means first-party AJAX and CGI endpoints used by the website itself, usually behind a session cookie and a page token.
Alternatives considered: Treat every page= route as internal. Reject third-party sources completely. Accept third-party endpoint lists without live confirmation.
Reason: The site mixes documented API calls, normal browser pages, and private AJAX calls behind the page= routing scheme. A single label would hide which endpoints are stable, which are scrape-only, and which need a logged-in session. Third-party tools found two real leads (the endorsement CGI and a card junking userscript), but community lists are often stale.
Outcome: MASTER.md inventory uses the three labels above. Official rows cite the official docs. Site rows cite observed pages and forms. Internal rows cite first-party JS or confirmed public tool source and are marked not executed where no session was used.

## 2026-12-31: Confirm official API requirements by live smoke test

Decision: Read the official API documentation in full, then smoke test representative official requests from the sandbox with an informative User-Agent.
Alternatives considered: Rely on the documentation alone. Implement the client first and test the format later.
Reason: M0 must record the current User-Agent requirement and rate limit, not old values from memory or wrappers.
Outcome: On 2026-12-31, a=version returned 13, a=useragent echoed the sent User-Agent, and nation, region, world, WA, card, and deck shard requests returned XML with ratelimit-limit: 50 and ratelimit-policy: 50;w=30 headers. MASTER.md records these values with the date. The exact User-Agent string format is deferred to M2, when the client has a version and a current nation. It must identify nstui and the using nation.

## 2026-12-31: Header-driven rate limiting, no hardcoded limit

Decision: Record the observed official limit (50 requests per 30 second flush bucket) in MASTER.md, but require the future client to read RateLimit-Policy, RateLimit-Limit, RateLimit-Remaining, and RateLimit-Reset headers and to honor Retry-After on blocking responses.
Alternatives considered: Hardcode 50 requests per 30 seconds. Use a fixed delay between requests.
Reason: The documented limit is a server-controlled bucket, and the headers are the current source of truth. A fixed delay wastes capacity and still fails when the bucket posture changes. Repeated hits can trigger a long lockout.
Outcome: The rule is recorded in MASTER.md under Requirements confirmed from docs. M2 must implement header-driven limiting and backoff on 429 and server errors.

## 2026-12-31: Official API authentication handling

Decision: Record that private Nation API shards and commands use HTTPS with X-Pin, X-Password, or X-Autologin, and that the client should authenticate once and reuse the returned X-Pin for bursts of requests.
Alternatives considered: Send the password or autologin code on every request. Store only the password.
Reason: The official docs state that rapid password or autologin logins return 409, while a valid X-Pin succeeds. A new login also invalidates the previous session, which matters if the user browses NationStates manually at the same time.
Outcome: MASTER.md records the auth methods and the PIN reuse rule. Credential storage format remains an M1 and M2 decision.

## 2026-12-31: HTML Script Rules treated as binding design constraints

Decision: Read the Script Rules for the HTML site in full and treat them as binding constraints for any future non-API work. Creating a nation, answering or dismissing an issue, and sending a telegram through the HTML site are prohibited actions and must never be automated or assisted through HTML. Endorsements, RMB posting, region moves, bans and ejects, card actions, and similar site actions are restricted actions: manual only, one deliberate request at a time, no queuing or delaying, and the next request waits for the complete response including redirects. Automatic HTML requests are limited to 10 per minute. Tools must identify themselves, and user-initiated requests must carry a userclick timestamp.
Alternatives considered: Treat the Script Rules as advisory. Avoid HTML endpoints entirely and note the rules in HANDOFF.md only.
Reason: The project purpose explicitly includes unofficial and internal endpoints, so M0 must capture the legal boundary at inventory time, not after a module is written. The official API docs also state that tools must use the Telegrams API to send telegrams, not the regular Telegrams page.
Outcome: MASTER.md records the constraints and flags affected inventory rows. A later milestone must classify each HTML or internal action as prohibited, restricted, or non-restricted before implementation.

## 2026-12-31: Record internal endpoints from first-party JS without executing them

Decision: Inventory internal AJAX and CGI endpoints from the website's own JavaScript and forms, but do not execute state-changing internal calls during M0. Mark them observed in source, not executed, with auth and rate limit recorded as session and token dependent where the code shows localid, chk, or asform tokens.
Alternatives considered: Call the read-only internal endpoints anonymously to confirm responses. Skip internal endpoints until an authenticated test session exists.
Reason: No authenticated NationStates session was available for M0. Several internal calls change state (likes, suppressions, deletes, card junking, endorsements on dispatches, telegram folder moves), and executing them without a test nation would be guessing at auth behavior. The JS still gives exact paths, parameters, and token requirements, which is what an inventory needs.
Outcome: Internal rows in MASTER.md carry source notes and the 2026-12-31 verification date with not-executed status. M5 must reverify each endpoint with a test session before implementing its module, per AGENTS.md.

## 2026-12-31: Nation endorsement goes through /cgi-bin/endorse.cgi

Decision: Record the nation endorsement action as POST or GET /cgi-bin/endorse.cgi with nation, localid, and action=endorse parameters, using a logged-in session. Classify it as internal. Note that an unendorse action value was not verified.
Alternatives considered: Record a page=endorse endpoint. Leave endorsements as unverified.
Reason: Targeted searches found no page=endorse route. The NationStates Script Rules discussion and two public tools (the Applesauce Chrome extension and a mass-endorsing userscript) show the same CGI path, parameters, and localid token taken from a logged-in nation page. The Applesauce source also shows localid being read from the logged-in page=create_region page.
Outcome: MASTER.md lists /cgi-bin/endorse.cgi as internal, observed in public tool source on 2026-12-31, not executed. Endorsing is a restricted action under the Script Rules, so any future implementation is manual and one request at a time.

## 2026-12-31: Do not automate nation restore through HTML

Decision: Do not implement automated nation restore or unlock through the HTML site.
Alternatives considered: Port the restoreRequest approach from the nsweb library. Log in through the site login form instead of the API.
Reason: The nsweb documentation itself states that automating restoreRequest violates the NationStates Script Rules. The official API provides autologin headers for session access, which is the documented path.
Outcome: The nsweb approach is recorded here as a dead end. Future login work uses the API authentication headers.

## 2026-12-31: Remove research captures and ignore them by default

Decision: Delete the .research* HTML and JS captures after recording findings in MASTER.md, and add .research* to .gitignore.
Alternatives considered: Commit the captures as evidence. Keep them untracked without an ignore rule.
Reason: The captures are third-party page content, they are bulky, and they go stale as the site changes. The distilled inventory with sources and dates is the durable record. An ignore rule prevents an accidental commit in a later session.
Outcome: Research files were removed from the working tree before the M0 commit. Only the project documents are committed.

## 2026-12-31: No dependencies added in M0

Decision: Add no dependencies and no code in M0.
Alternatives considered: Scaffold the Cargo project during M0.
Reason: M0 is inventory only. M1 owns the project skeleton, and AGENTS.md allows only the first unchecked milestone per session.
Outcome: No Cargo project exists yet. Dependency decisions start in M1.

## 2026-12-31: Failed attempt: reading uploaded docs with read_file

Decision: Record that read_file returned unsupported application/octet-stream for the uploaded AGENTS.md, HANDOFF.md, and MASTER.md.
Alternatives considered: Retry read_file with different paths.
Reason: The upload detection, not the path, caused the failure.
Outcome: The documents were read with shell cat instead. Later sessions should use cat for these uploads.

## 2026-12-31: Failed attempt: clone checks on an empty repository

Decision: Record that the first clone command chain exited 128 when Git ran status and log checks, because the remote repository had no commits and no main branch yet.
Alternatives considered: Treat the clone as failed and reclone.
Reason: The directory and .git were created correctly. The GitHub API confirmed the repository was empty, which was the pre-existing state, not a clone error.
Outcome: The local clone at /home/user/nstui is the working tree. The first commit establishes main.

## 2026-12-31: Failed attempt: token not present in shell environment

Decision: Record that GITHUB_TOKEN was unset in the initial shell environment. The user-provided token material was used only by sourcing it into command environments, never printed, never committed, and never left in the git remote.
Alternatives considered: Ask the user to re-send the token. Write the token into a repo-local file.
Reason: The user weighed the risk and authorized use of the token through the environment. A repo-local copy would risk committing a secret.
Outcome: GitHub API checks confirmed the authenticated user ianthella and the empty ianthella/nstui repository. The remote URL is the clean HTTPS URL with no credential.

## 2026-12-31: Failed attempt: wrong nation and region URL forms

Decision: Record that /page=region/(name) and /page=nation/(name) returned Page Not Found.
Alternatives considered: Keep testing page= variants for nation and region detail pages.
Reason: The live site uses canonical path forms /region=(name) and /nation=(name), confirmed on fetched pages.
Outcome: MASTER.md lists the observed canonical forms. Do not retry the page= forms for nation and region detail pages.

## 2026-12-31: Failed attempt: broad web searches for internal endpoints

Decision: Record that broad searches for unofficial and internal NationStates endpoints returned mostly the official API docs, wrapper libraries, and unrelated cgi-bin projects, with no authoritative internal endpoint list.
Alternatives considered: Repeat generic searches with different wording. Trust a community page catalog as final.
Reason: No single public catalog of internal endpoints exists. The website's own HTML and JS are the reliable source, and the 2018 community page catalog found by search is stale.
Outcome: Inventory sources are the official docs, fetched site HTML, fetched first-party JS, and two confirmed public tool sources. Broad generic searches should not be repeated for this.

## 2026-12-31: Failed attempt: authenticated form actions without a session

Decision: Record that login-gated targets fetched anonymously (region control, change region, telegrams, settings) returned login shells only, so their authenticated form actions and fields remain unverified.
Alternatives considered: Guess the form fields from page names and public screenshots. Create a test nation during M0.
Reason: Guessed fields would enter the inventory as facts. Nation creation through a script is also a prohibited action under the Script Rules.
Outcome: Those rows are marked as anonymous shells observed, actions unverified. Verifying them needs a user-provided test session in a later milestone, recorded as an open question in HANDOFF.md.

## 2026-12-31: M0 completion criteria

Decision: Mark M0 complete with internal and login-gated rows explicitly marked not executed or unverified, rather than leaving M0 open until an authenticated session exists.
Alternatives considered: Leave M0 unchecked because some internal endpoints were not executed. Drop unverified endpoints from the inventory.
Reason: M0 asks for an inventory with status and last verified date per endpoint. Recording observation status honestly satisfies that. Dropping rows would lose verified source information, and the unverified execution risk is carried into M5 where each module must reverify anyway.
Outcome: M0 is checked off in MASTER.md. M1 is the next milestone. No other milestone was started.

## 2026-12-31: Failed attempt: clone embedded the token in the git remote

Decision: Record that the M1 session cloned with the token inside the HTTPS URL, which wrote the token into .git/config as the origin URL.
Alternatives considered: Leave the URL as is because the remote was never committed. Delete and reclone without recording the mistake.
Reason: .git/config is inside the repository directory and would be picked up by a careless archive or copy. The entry was found during the M1 session before any commit or push.
Outcome: origin was reset to https://github.com/ianthella/nstui.git. A grep of .git/config confirmed no token remains. Later pushes pass the token through GIT_ASKPASS, read from the GITHUB_TOKEN environment variable, using a helper script in /tmp that holds no token and is deleted after use. The token file in /home/user/uploads was set to mode 600, because AGENTS.md forbids world-readable local config files. Later sessions must not clone or push with a token in the URL.

## 2026-12-31: Failed attempt: rustfmt and clippy from the static dist tarballs

Decision: Record that rustfmt and clippy cannot be run locally in this sandbox.
Alternatives considered: Copy the 1.85.1 rustfmt and clippy tarballs from static.rust-lang.org into ~/.cargo/bin. Symlink the hash-named librustc_driver into place. Install the rustfmt and clippy packages with apt.
Reason: The static tarballs were built against a different librustc_driver than the Debian system rustc (/usr/lib/x86_64-linux-gnu/librustc_driver-2ac4dc0e5fac42cf.so). Running rustfmt failed with "error while loading shared libraries", and after a symlink with the expected hash name it failed with an undefined symbol in libstd (_ZN3std2fs11OpenOptions5_open). apt-get is not usable because the user has no root access and /var/lib/apt/lists is not writable. Cargo's built-in fmt and clippy subcommands are not installed.
Outcome: The broken binaries were removed from ~/.cargo/bin. cargo build, cargo test, and the release build run locally. cargo fmt --check and cargo clippy did not run locally. The M1 CI workflow runs both on push, and the first green CI run is the verification gate for format and lint. Code written in M1 was formatted by hand to rustfmt defaults with max width 100. HANDOFF.md records this as an open verification item.

## 2026-12-31: Crate edition, MSRV, and toolchain pin

Decision: Use edition 2021 and rust-version 1.85. Pin CI to Rust 1.85.1 through the dtolnay/rust-toolchain action.
Alternatives considered: Edition 2024, which is stable in 1.85. Float on the stable channel in CI.
Reason: Edition 2021 is mature and has no migration risk for a first skeleton. The MSRV matches the toolchain in the sandbox, so local builds and CI test the same compiler. A pinned toolchain keeps CI results reproducible. The pin is revised in M2 or M8 when the toolchain is updated.
Outcome: Cargo.toml sets edition = "2021" and rust-version = "1.85". The CI workflow pins 1.85.1.

## 2026-12-31: Lint configuration

Decision: Set unsafe_code = "forbid" in the rust lint table. Set unwrap_used and expect_used to "deny" in the clippy lint table. CI runs clippy with --all-targets and -D warnings.
Alternatives considered: Allow unwrap in tests through a cfg_attr. Set the lints only in CI flags and not in Cargo.toml.
Reason: AGENTS.md forbids unwrap and expect outside tests and asks for warnings to be errors. Putting the rules in Cargo.toml makes them apply to every local build, not only to CI. Tests in this repository return values or use assert macros, so the deny rule applies to tests too and no exception is needed.
Outcome: Cargo.toml has the [lints] tables. No unwrap or expect appears in the code. Clippy has not run locally (see the failed attempt above).

## 2026-12-31: Release profile tuned for size

Decision: Release profile sets opt-level = "s", lto = true, codegen-units = 1, panic = "abort", and strip = "symbols". Dev profile sets debug = "line-tables-only".
Alternatives considered: opt-level = 3 for speed. panic = "unwind" so that drop guards run during a panic.
Reason: AGENTS.md says binary size matters and the profile is tuned for size and speed. opt-level "s" is the size-leaning choice. Speed will be measured in M8 with recorded numbers, and the setting is changed only if the measurements require it. panic = "abort" fits the rule that normal flow does not panic, and it shrinks the binary. Its consequence is that unwinding does not run drop guards. Therefore the M3 terminal restore must use a panic hook, not a drop guard alone. Line-table debug info keeps dev builds fast and the target directory small.
Outcome: The release build is 330,160 bytes for the M1 skeleton (MASTER.md, Binary size). The M3 entry records the panic hook requirement in HANDOFF.md.

## 2026-12-31: No dependencies in M1

Decision: Add no crate dependencies in M1.
Alternatives considered: Add ratatui, crossterm, or a serialization crate now, so later milestones start with them in place.
Reason: M1 is the skeleton. Adding crates now increases compile time and binary size without any code that uses them. The first dependency is added in the milestone that needs it, with its own entry.
Outcome: Cargo.toml has an empty [dependencies] table. Cargo.lock lists only the nstui package.

## 2026-12-31: TUI crates: ratatui with crossterm, added in M3

Decision: Use ratatui for rendering and crossterm for terminal input, mode switching, and mouse events. Add both in M3, not M1, and pin their versions when they are added. Disable ratatui default features if they bring in crates that the app does not use, and record the choice then.
Alternatives considered: A hand-written console layer on the Windows console API through windows-sys. termion, which is Unix-only and does not meet the Windows 10 target. cursive. tui-rs, which is the unmaintained predecessor of ratatui.
Reason: Terminal handling is named in AGENTS.md as a large, risky problem where an established library is preferred. crossterm supports Windows, and it is the usual pairing with ratatui. The crates.io index on 2026-12-31 lists ratatui 0.30.2 as the current release. Writing the widget layer by hand would cost more than the dependency and carry more risk.
Outcome: No code uses these crates yet. The M3 dependency entry records the exact versions and features, the binary size impact, and the reason for each crate.

## 2026-12-31: Config file location and format

Decision: The config file is %APPDATA%\nstui\config.txt. It is plain key=value text, one setting per line, with # comments. It is parsed by hand in src/config, with no crate.
Alternatives considered: TOML through the toml crate. JSON through serde_json. Storing the file in the executable directory.
Reason: The app has only a few settings, including the update preference. A hand-written line parser is small and easy to get right, and AGENTS.md prefers no crate for a small helper. A file in %APPDATA% is per user and not in the program directory, which matters because the update flow replaces the executable. TOML and JSON would add dependencies for a format that needs no nesting.
Outcome: No config code exists yet. M3 implements the parser with unit tests. Passwords and PINs are not stored in the config file. Credential storage is decided in M2 and logged then.

## 2026-12-31: CI workflow scope for M1

Decision: The CI workflow runs on every push, on Linux only. It runs cargo fmt --all -- --check, cargo clippy --all-targets --locked -- -D warnings, and cargo test --locked. It caches with Swatinem/rust-cache. Actions are pinned to major tags.
Alternatives considered: Run CI on pull requests only. Add a Windows job now. Pin every action to a full commit SHA.
Reason: AGENTS.md asks for fast checks on every push on Linux. The Windows release build is limited to version tags and belongs to M7. Full SHA pinning is stronger supply chain practice, but it adds maintenance cost in M1. It is a candidate for the M8 hardening review.
Outcome: .github/workflows/ci.yml is committed. The first push is the first real CI run. Its result is checked in the next session. Whether Actions is enabled on the repository is not confirmed by M1.

## 2026-12-31: Commit Cargo.lock and ignore target

Decision: Commit Cargo.lock because nstui is a binary. Add /target to .gitignore.
Alternatives considered: Ignore Cargo.lock as a library crate would. Leave target untracked without an ignore rule.
Reason: A binary's dependency versions should be reproducible, and CI uses --locked to enforce that. target is build output and can be large.
Outcome: .gitignore has /target and .research*. Cargo.lock is committed.

## 2026-12-31: Module layout and skeleton scope

Decision: Create the module layout from MASTER.md as empty stubs with a doc comment each: app, ui, api (with official, unofficial, internal), http, config, and update. Add tests/fixtures/ with a .gitkeep. The only behavior in M1 is the --version and -V flags, which print "nstui <version>" and exit 0. An unknown argument prints a one-line error that names the argument and the next step, and exits 2.
Alternatives considered: Add a typed error enum in M1. Add a placeholder TUI loop.
Reason: The M1 goal is a building, testable skeleton. A typed error enum with no producers would be dead code and would fail the -D warnings gate. A TUI placeholder would be work for M3. --version gives CI one real test and gives the binary one observable behavior.
Outcome: The binary builds and tests pass locally (1 unit test). Typed error enums are introduced in M2 with the first fallible code.

## 2026-12-31: Architecture note on the sandbox build

Decision: Record that cargo build --locked failed on an empty repository only because Cargo.lock did not exist yet. The first unlocked build creates it, and later locked builds pass.
Alternatives considered: Commit Cargo.lock by hand. Drop --locked from CI.
Reason: The failure is expected behavior. CI must keep --locked so that a missing or stale lock file fails the build.
Outcome: Cargo.lock is generated by the first build and committed. CI uses --locked.

## 2026-12-31: License left open

Decision: Do not choose a license in M1.
Alternatives considered: Pick MIT or Apache-2.0 as the default for the skeleton.
Reason: The license controls how others may use the code. It is the user's decision, and MASTER.md lists it as not chosen. AGENTS.md says to ask the user about decided items, and this item is not decided.
Outcome: No LICENSE file exists. HANDOFF.md asks the user to choose.

## 2026-12-31: First CI run result for M1

Decision: Record that the first push CI run (commit f3169c7, run 52994413822) passed every step, including cargo fmt --all -- --check and cargo clippy --all-targets --locked -- -D warnings.
Alternatives considered: Leave the format and lint gate marked unverified in HANDOFF.md until a later session checks it.
Reason: The sandbox cannot run rustfmt or clippy, so the CI run is the only check of formatting and lint. The run is recorded here so that later sessions can rely on it and skip the same check.
Outcome: HANDOFF.md now lists the gate as verified by CI on f3169c7. The CI workflow is confirmed to run on push and to use the pinned toolchain.
