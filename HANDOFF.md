# Handoff

## Status

M0 is complete. The API inventory in MASTER.md is filled in. No code exists yet.

## Last session

2026-12-31, M0 only. Read AGENTS.md, HANDOFF.md, and MASTER.md. Read the official NationStates API documentation and the HTML site Script Rules in full. Ran live smoke tests against the official API (version, useragent, nation, region, world, WA, card, and deck shards). Fetched site pages and first-party JS to inventory unofficial and internal endpoints. Created DECISIONS.md. Deleted the raw research captures and added them to .gitignore. Checked off M0 in MASTER.md. Did not start M1.

## Next milestone

M1: Project skeleton. See MASTER.md.

## In progress

Nothing.

## Blockers

None for M1.

## Open questions

- No authenticated NationStates session was available in M0. Login-gated page forms (region control, settings, telegrams, change region, UN status) are inventoried from anonymous shells only. Their authenticated actions and fields are unverified.
- Internal AJAX and CGI endpoints are inventoried from first-party JS and confirmed in two cases by public tool source. They were not executed. M5 must reverify each one with a test session before implementing its module.
- Internal endpoint rate limits are not published. Apply the Script Rules limits until verified.
- The exact User-Agent string format is deferred to M2. It must identify nstui and the using nation.

## Build and test

Not defined yet. M1 sets these. No build or tests were run in M0 because no code exists.

## Notes for next session

- Read AGENTS.md, then HANDOFF.md, then MASTER.md, then DECISIONS.md.
- Work on M1 only.
- Do not automate actions prohibited by the official docs or the Script Rules. Prohibited through HTML: creating a nation, answering or dismissing an issue, sending a telegram. Restricted actions are manual only, one request at a time.
- Respect the official API rate limit from response headers. Do not hardcode 50 requests per 30 seconds.
- Research captures matching .research* are gitignored. Record findings in MASTER.md and DECISIONS.md instead of committing captures.
