# AGENTS.md

Rules for every agent working on nstui. Read this file first.

## Session protocol

1. Read AGENTS.md, HANDOFF.md, MASTER.md, and DECISIONS.md (if it exists) before changing anything.
2. Work on the first unchecked milestone in MASTER.md only. Do not start a second milestone.
3. If a milestone is too large for one session, split it into smaller items in MASTER.md, record the split in DECISIONS.md, and complete the first item.
4. Before stopping:
   - Run the build and test commands listed in HANDOFF.md. Fix failures caused by your changes.
   - Check the box for completed items in MASTER.md.
   - Overwrite HANDOFF.md with the current state.
   - Append to DECISIONS.md.
   - Commit with a message that names the milestone or item.
   - Push if the environment allows it.
5. Stop. Report that the session is complete in one line. Do not add a summary of the work unless the user asks for one.
6. If a blocker stops progress, record it as the first item in HANDOFF.md and stop.

## Decisions

- DECISIONS.md is created and maintained by agents. It is append-only.
- Each entry has: date, decision, alternatives considered, reason, and outcome.
- Record every failed attempt with what failed and why. Later agents must be able to skip dead ends.
- Every new dependency gets an entry with its reason.
- Decisions the user has already made are listed in MASTER.md under "Decided". Do not reopen them. Ask the user if a decided item seems wrong.

## Output style

- No em dashes. Use commas, colons, periods, or parentheses.
- No emoji in code, docs, UI text, or commit messages.
- No AI footers, signatures, sign-offs, or references to the assistant in any file, commit, or app output.
- The app has no personality. UI text is short and direct. No greetings, no chatter, no filler.
- Errors state what failed and what to do next.
- Docs are plain and factual. No marketing language.

## Code standards

- Strong types. Use newtypes for IDs and units. Use enums for states. Avoid stringly typed APIs.
- No `unwrap` or `expect` outside tests. Where an infallible case is used, document why.
- Errors are typed enums. Normal flow does not panic.
- Modules are small and have one purpose. Each NationStates API area lives in its own module behind a clear boundary.
- Unofficial and internal endpoints live in their own module. Each has a source note and a "last verified" date.
- Treat all API responses as untrusted input. Validate before use.
- Prefer streaming and borrowing over copying. Measure before claiming a speedup, and record the measurement in MASTER.md.
- No secrets in the repository. Local config files must not be world-readable.
- Format with `cargo fmt`. Lint with `cargo clippy` and treat warnings as errors.
- Unit tests cover parsing and logic. Integration tests run against recorded fixtures. CI never calls the live NationStates API.

## Dependencies

- Minimal dependencies. The binary size matters.
- If a function is small and easy to write correctly, write it. Do not add a crate for one small helper.
- Use established libraries for large, hard problems where a hand-written version would be risky. Examples: TLS, terminal handling, serialization.
- Each new dependency needs a DECISIONS.md entry with the reason.
- Check the binary size impact before each release and record it in MASTER.md.

## NationStates API rules

- Send a custom User-Agent that identifies nstui and the user's nation. Confirm the current requirement in the official API docs and record it in MASTER.md.
- Confirm the current rate limit in the official API docs. Record the limit in MASTER.md. Enforce it in code.
- Back off on 429 and on server errors. Never retry in a tight loop.
- Cache responses where the data is stable.
- Mark every endpoint as official, unofficial, or internal in MASTER.md.
- Do not automate actions that the official docs or site terms prohibit. If unsure, record the question in HANDOFF.md.

## Build and CI

- Every push: format check, clippy, and tests on a Linux runner.
- Windows release build runs only on version tags in the form vX.Y.Z.
- Use dependency caching.
- Build the release binary once per release. Later steps reuse the artifact.
- Release profile is tuned for size and speed. Dev profile stays fast to compile.

## Update feature

- Single binary. Stable channel only.
- Off by default. On first launch, the app asks whether to enable updates. The answer is saved in the config file.
- Checks for updates on launch only.
- Update flow: download the new exe, rename the running exe to `.old`, place the new exe at the original path, launch the new exe, then exit the old process.
- On start, delete any leftover `.old` file.
- Verify the download against the SHA256 checksum published with the release.
- No code signing.
- The update flow does not restore state. The new version starts fresh.
- Windows only.
