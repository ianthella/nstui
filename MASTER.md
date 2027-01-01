# nstui: master

Reference for the project. Keep it current. Agents update it when facts change.

## Purpose

nstui is a native terminal client for NationStates. It covers the official API, the unofficial endpoints, and the internal endpoints the website uses. It lets users read and act on their nation from the terminal.

## Target

- Windows 10 and later.
- Single binary.
- Native Rust.
- Mouse and color support.
- Direct interface. No personality in app text.

## Principles

Type-strict, battle-tested, modular, scalable, optimized, minimal dependencies, secure, direct.

## Decided

These were decided by the user. Do not reopen them without asking.

- Name: nstui.
- Language: Rust.
- Platform: Windows 10 and later only.
- Binary: one executable.
- Release channel: stable only.
- Updates: off by default. First launch asks the user to enable them.
- Update check: on launch only.
- Update method: rename running exe to `.old`, place new exe, launch new, exit old.
- State restore after update: none.
- Code signing: none. SHA256 checksum verification is used.
- Release builds: GitHub Actions, triggered by version tags.
- Dependencies: write small helpers by hand. Use established libraries for large, hard problems.
- Scope: read and act on the user's nation, not only read.

## Open

- License: not chosen. Left open in M1 because the license is a legal choice for the user. Asked in HANDOFF.md.
- TUI crates: decided by agent in M1, added in M3. ratatui 0.29.0 (default features off, crossterm feature only) and crossterm 0.28.1 (default features off, events and windows features). ratatui 0.30.x needs Rust 1.86 or 1.88 and does not build on the Rust 1.85.1 pin. `instability` is pinned at 0.3.10 in Cargo.lock for the same reason. See DECISIONS.md, 2026-12-31, M3 TUI crates and instability entries.
- Config file location and format: decided by agent in M1, implemented in M3. Plain key=value file at %APPDATA%\nstui\config.txt on Windows, parsed by hand, no passwords stored (secret keys are rejected). Non-Windows fallback for development and CI: $XDG_CONFIG_HOME/nstui/config.txt, or $HOME/.config/nstui/config.txt. See DECISIONS.md, 2026-12-31, M3 config entries.
- Credential storage for X-Pin and autologin: decided in M2 and confirmed in M3 (in memory only, never in the config file). M3 ships no persistence and no authenticated call. Any persistence needs a secure store decision in M4 before an authenticated call ships (candidate: Windows Credential Manager through an established crate). See DECISIONS.md, 2026-12-31, M2 credential storage and M3 credential storage entries.

## Milestones

- [x] M0: API inventory. Read the official NationStates API docs. Find unofficial and internal endpoints. Fill in the API inventory below with method, source, auth, rate limit, status, and last verified date.
- [x] M1: Project skeleton. Cargo project, module layout, format and lint config, release profile, fast CI checks on push. Record build and test commands in HANDOFF.md.
- [x] M2: Core client. HTTP layer, User-Agent, rate limiter, backoff, caching, typed errors, fixture-based tests.
- [x] M3: TUI shell. Terminal setup and restore, event loop, mouse, colors, navigation, config file, first-launch prompt for updates.
- [ ] M4: Official endpoints. Implement by area. Split into items as needed and record the split (split decided 2026-12-31, see DECISIONS.md).
  - [x] M4.1: Public official reads foundation. Validated shard scopes and lists (`query`), RegionName, `a=version` parser, public nation summary parser (NAME, REGION), typed parse errors, fixture tests. No authenticated call. Done 2026-12-31.
  - [x] M4.2: Worker plumbing. Run official requests on a worker thread with the M3 cancellation flag, and wire `App::begin_wait` and `App::finish_wait` to it. No endpoint screens yet. Done 2026-12-31: `src/worker`, cancellable client path, wait ids, and one real public job (the `v` version check).
  - [x] M4.3: Public region and world shards (parsers and fixtures, live rechecks recorded). Done 2026-12-31: region summary (name, delegate, factbook, flag, embassies, officers, tags), region and world happenings, world summary (numnations, numregions, newnations, featuredregion, lasteventid), and the regionsbytag list. Four recorded fixtures, typed shard parameters in `query`, and unit plus integration tests. No endpoint screen consumes the parsers yet, and no authenticated call was made.
  - [ ] M4.3a: Region and World screens. A typed worker payload replaces the status-line payload, and the Region and World screens render the parsed data. Needs a decision on which region the Region screen loads.
  - [ ] M4.4: Public WA shards (wa=0 to 3). Confirm the council id mapping live before parsing.
  - [ ] M4.5: Public Trading Cards shards (read only).
  - [ ] M4.6: Credential secure-store decision (recorded in Open and DECISIONS.md) before any authenticated call. Then private nation shards (dossier, issues, notices, and others), read only.
  - [ ] M4.7: Private nation commands (issue, gaadopt, giftcard, junkcard, dispatch, rmbpost; BETA where marked). Script Rules classification checked per command before code.
  - [ ] M4.8: Server-Sent Events stream (`/api/...`), on a worker thread, with reconnect limits.
  - [ ] M4.9: Verification API (`a=verify`).
  - [ ] M4.10: Daily dumps with If-Modified-Since and Last-Modified.
- [ ] M5: Unofficial and internal endpoints. Each in its own module with source note and last verified date.
- [ ] M6: Update feature. Check on launch, SHA256 verification, swap flow, `.old` cleanup.
- [ ] M7: Release workflow. Tag-triggered Windows build, checksum publish, release notes.
- [ ] M8: Hardening. Review for security and failure modes. Fuzz parsers. Performance pass with recorded measurements. Binary size check.

Agents may split a milestone into items. Record the split here and in DECISIONS.md.

## API inventory

One row per endpoint or endpoint group. Sources used in M0: the official API documentation at https://www.nationstates.net/pages/api.html (read in full on 2026-12-31) with live smoke tests the same day; anonymous fetches of site HTML in 2026-12-31; first-party JS (ns.compat_v1798615137.js and activity.compat_v1795759865.js) fetched the same day; and public tool source for two endpoints (esfalsa/applesauce and the NationStates mass endorsing userscript for /cgi-bin/endorse.cgi, the dithpri/RCES deck userscript for the junkcard path). Type is one of: official (documented API), unofficial (browser-facing site pages and forms), internal (website AJAX and CGI endpoints, usually session and token dependent).

| Endpoint | Type | Source | Auth | Rate limit | Status | Last verified |
|---|---|---|---|---|---|---|
| GET /cgi-bin/api.cgi?a=version and a=useragent | official | Official API docs; live smoke test | None. Informative User-Agent required | Header-driven API bucket (see Requirements) | Documented; smoke tested (version returned 13, useragent echoed the sent value) | 2026-12-31 |
| GET /cgi-bin/api.cgi?nation=(name) standard, and public shards via q=(shard)+... | official | Official API docs; live smoke test of representative shards | None. Informative User-Agent required | Header-driven API bucket | Documented; representative shards smoke tested. Full shard list is in the official docs | 2026-12-31 |
| Nation private shards via q=dossier, issues, issuesummary, nextissue, nextissuetime, notices, packs, ping, rdossier, unread | official | Official API docs | HTTPS plus X-Pin, X-Password, or X-Autologin | Header-driven API bucket | Documented; not smoke tested (no credentials in M0) | 2026-12-31 |
| Nation private command c=issue with issue=(n) and option=(n), dismiss with option=-1 | official | Official API docs | HTTPS plus X-Pin, X-Password, or X-Autologin | Header-driven API bucket | Documented; not smoke tested | 2026-12-31 |
| Nation private commands c=gaadopt, giftcard, junkcard, dispatch, rmbpost using mode=prepare then mode=execute with token (BETA) | official | Official API docs | HTTPS plus X-Pin, X-Password, or X-Autologin | Header-driven API bucket | Documented; not smoke tested. BETA, subject to change | 2026-12-31 |
| GET /cgi-bin/api.cgi?region=(name) standard, and shards via q=(shard)+... (census, delegate, dispatches, embassies, factbook, flag, happenings, history, messages, officers, poll, power, tags, and others) | official | Official API docs; live smoke test of representative shards | None. Informative User-Agent required | Header-driven API bucket | Documented; representative shards smoke tested | 2026-12-31 |
| GET /cgi-bin/api.cgi?q=(shard)+... world shards (banner, census, dispatchlist, factions, featuredregion, happenings, lasteventid, nations, newnations, numnations, numregions, poll, regions, regionsbytag, tgqueue, and others) | official | Official API docs; live smoke test (numnations, numregions) | None. Informative User-Agent required | Header-driven API bucket. Do not rapidly poll happenings; use SSE | Documented; representative shards smoke tested | 2026-12-31 |
| GET /cgi-bin/api.cgi?wa=0, 1, 2, or 3 with shards (counts, members, delegates, happenings, proposals, resolution, voters, and others) | official | Official API docs; live smoke test of counts | None. Informative User-Agent required | Header-driven API bucket | Documented; representative shards smoke tested. wa=3 GA, wa=2 SC, wa=1 Legacy, wa=0 cross-council lookup | 2026-12-31 |
| GET /api/(bucket)+... Server-Sent Events stream, optional nation:(name) or region:(name) filter, buckets include law, change, dispatch, rmb, embassy, eject, admin, move, founding, cte, vote, resolution, member, endo, all | official | Official API docs | None. Informative User-Agent required | 20 concurrent connections per IP. Global limit unpublished, 429 when exceeded. Initial request has no normal bucket cost per docs | Documented; not connected in M0 | 2026-12-31 |
| /cgi-bin/api.cgi?a=sendTG with client, tgid, key, and to parameters | official | Official API docs | Region Client Key held by an officer with Communications authority. One active key per region, secret | Recruitment 1 per 180s. Non-recruitment 1 per 30s. Failures return X-Retry-After | Documented; not smoke tested. Sending telegrams through the regular Telegrams page with a script is a violation | 2026-12-31 |
| Verification: site page page=verify_login, then /cgi-bin/api.cgi?a=verify with nation and checksum, optional shared token and q shards | official | Official API docs | Nation visits the site page. Grants no control of the nation | Header-driven API bucket for the api.cgi call | Documented; not smoke tested | 2026-12-31 |
| Daily dumps: /pages/nations.xml.gz, /pages/regions.xml.gz, and card dump /archive/other/cardlist_S(season).xml.gz | official | Official API docs | None | At most daily. Use If-Modified-Since and Last-Modified | Documented; headers not tested in M0 | 2026-12-31 |
| Trading Cards API shards q=card+info with cardid and season, and q=cards+deck, info, asksbids, collections, collection, auctions, trades (BETA) | official | Official API docs; live smoke test (card info and deck returned XML) | None for the tested public shards. Informative User-Agent required | Header-driven API bucket | Documented; representative shards smoke tested. Card actions are commands, listed above | 2026-12-31 |
| POST / login form (logging_in=1, nation, password, optional autologin=yes) and GET /page=login | unofficial | Site HTML fetched 2026-12-31 | Own nation password for login. Gated pages post back with target and target_parameters fields | Script Rules: automatic requests 10 per minute max. Manual login is a site action, not a script action | Observed anonymously. Cookie behavior after login not tested | 2026-12-31 |
| GET /nation=(name) plus detail=factbook, policies, people, government, economy, rank, trend, with optional censusid | unofficial | Site HTML fetched 2026-12-31 | None to view | Script Rules automatic limit applies to tools | Observed anonymously | 2026-12-31 |
| GET /region=(name) plus subroutes for RMB, activity, history, rank, maps, and census | unofficial | Site HTML fetched 2026-12-31 | None to view | Script Rules automatic limit applies to tools | Observed anonymously | 2026-12-31 |
| GET /page=region_admin/region=(name), /page=region_history/region=(name), /page=region_rank/region=(name), /page=maps/region=(name), /page=display_region_rmb/region=(name) | unofficial | Site HTML fetched 2026-12-31 | region_admin is public to view. Control actions need an officer session | Script Rules automatic limit to view. Officer actions are restricted actions | Observed anonymously. Logged-out region_admin shows no action forms | 2026-12-31 |
| GET /page=region_control/region=(name) | unofficial | Site HTML fetched 2026-12-31 | Logged-in officer session required | Restricted actions once logged in | Anonymous fetch returned a login shell only. Authenticated actions unverified | 2026-12-31 |
| GET /page=un, /page=ga, /page=sc, /page=wasec, /page=list_un, /page=wa_compliance, /page=UN_proposal/council=(n), /page=WA_past_resolutions/council=(n), /page=WA_past_resolution/id=(n)/council=(n) | unofficial | Site HTML fetched 2026-12-31 | None to view. Voting and joining need a session | Script Rules automatic limit to view. Votes and WA actions are restricted or prohibited per Script Rules once logged in | Observed anonymously for the main pages | 2026-12-31 |
| GET /page=activity/view=(scope)/filter=(filter) | unofficial | Site HTML fetched 2026-12-31 | None to view the public views | Script Rules automatic limit applies to tools | Observed anonymously | 2026-12-31 |
| GET /page=list_nations, /page=list_regions, /page=list_entities with censusid, optional region, mode=g, and start paging | unofficial | Site HTML fetched 2026-12-31 | None to view | Script Rules automatic limit applies to tools | Observed anonymously | 2026-12-31 |
| GET /page=dispatches with category and subcategory, /page=dispatch/id=(n), GET /page=dispatch_search with the dsearch form fields | unofficial | Site HTML fetched 2026-12-31 | None to view and search | Script Rules automatic limit applies to tools | Observed anonymously | 2026-12-31 |
| GET /page=deck/nation=(name), /page=deck/card=(id)/season=(n), market, auctions, collections, and trades views with filters | unofficial | Site HTML fetched 2026-12-31 | None to view. Card actions need the owner session | Script Rules automatic limit to view. Any Trading Card action is restricted | Observed anonymously (public deck page). Action forms need a session | 2026-12-31 |
| POST /page=dossier with nation and chk fields | unofficial | Site HTML fetched 2026-12-31 | Session cookie. Anonymous fetch posts to a login gated flow | Script Rules limits apply. Confirm classification before implementation | Form observed anonymously. Logged-in behavior unverified | 2026-12-31 |
| GET /page=telegrams, /page=settings, /page=change_region, /page=UN_status | unofficial | Site HTML fetched 2026-12-31 | Logged-in session required | Sending a telegram via these pages is prohibited. Region moves are restricted | Anonymous fetches returned login shells or empty action shells only. Authenticated forms unverified | 2026-12-31 |
| GET /page=faq, /page=news, /page=about, /page=privacy, /page=legal, /page=store, /page=forgot_password, /page=create_nation | unofficial | Site HTML and site links observed 2026-12-31 | None to view most pages. Account actions need a session | Script Rules automatic limit applies to tools. Scripting nation creation is prohibited | Observed as linked public pages. Not individually fetched in M0 | 2026-12-31 |
| POST or GET /cgi-bin/endorse.cgi with nation=(target), localid=(token), action=endorse | internal | Public tool source 2026-12-31 (Applesauce logic.js, mass endorsing userscript). Form action is on the logged-in nation page | Logged-in WA nation session plus localid token. Both nations must be WA members in the same region | Script Rules: endorsements are restricted. One deliberate request at a time, wait for the complete response | Observed in public tool source; not executed. An unendorse action value was not verified | 2026-12-31 |
| GET /cgi-bin/ajax.cgi?n=y and a=ac with mode and name parameters (mention autocomplete, JSON) | internal | First-party JS fetched 2026-12-31 | Session cookie where the page requires login, otherwise public | Not published. Apply Script Rules limits until verified | Observed in source; not executed | 2026-12-31 |
| POST /cgi-bin/upload.cgi (banner upload form action set in JS) | internal | First-party JS fetched 2026-12-31 | Logged-in session | Not published. Own-nation change, confirm before implementation | Observed in source; not executed | 2026-12-31 |
| POST /page=ajax2/a=tgpreview (optional mass=1, recruit=(n)), POST /page=ajax2/a=preview/format=2, POST /page=ajax/a=rcontrolpreview, POST /page=ajax2/a=rmbpreview, each with a message field | internal | First-party JS fetched 2026-12-31 | Session cookie and page tokens where present | Not published. Apply Script Rules limits until verified | Observed in source; not executed | 2026-12-31 |
| GET /page=ajax/a=rmb/region=(name)/offset=(n), GET /page=ajax2/a=rmbquote/postid=(n) | internal | First-party JS fetched 2026-12-31 | Session cookie where the region RMB requires it | Not published. Apply Script Rules limits until verified | Observed in source; not executed | 2026-12-31 |
| POST /page=ajax3/a=rmblike or rmbunlike/postid=(n). POST /page=ajax3/a=(action)/region=(name)/postid=(n) with actions rmbsuppress, rmbunsuppress, rmbmod-suppress, rmbdelete, rmbmoddelete | internal | First-party JS fetched 2026-12-31 | Logged-in session plus localid token added by ajax3Request when the page supplies one | Script Rules: posting and suppression actions are restricted. Manual only, one at a time | Observed in source; not executed | 2026-12-31 |
| GET /page=ajax2/a=reports with optional view, filter, beforeid. GET /page=ajax5/a=self, region, spitdossier, or rdossier for SSE target resolution | internal | First-party JS fetched 2026-12-31 | Session cookie. Activity JS builds SSE URLs from these responses | Not published. Loading report-style pages can be restricted. Confirm before implementation | Observed in source; not executed | 2026-12-31 |
| GET /page=ajax2/a=dispatches with optional category, subcategory, sort. GET /page=ajax2/a=checknationname/name=(name)/, genrandomnames, pl/pl=(text), showpoll/p=(n)/s=(n), whois/nation=(name)/format=2, refresh/nation=(name). POST /page=ajax2/a=asform_refresh with asform_tokens | internal | First-party JS fetched 2026-12-31 | Session cookie and asform tokens where the page supplies them | Not published. Apply Script Rules automatic limit until verified | Observed in source; not executed | 2026-12-31 |
| GET /page=ajax5/a=notices, GET /page=ajax5/a=spitdossier with optional dtype=1, GET /page=panel/template-overall=none, GET /page=blank/template-overall=none/ping=1 | internal | First-party JS fetched 2026-12-31 | Logged-in session | Not published. Apply Script Rules limits until verified | Observed in source; not executed | 2026-12-31 |
| GET with parameters /page=ajax (census and trend chart data built from stats and scope parameter lists in JS) | internal | First-party JS fetched 2026-12-31 | None observed in the call pattern | Not published. Apply Script Rules automatic limit until verified | Observed in source; purpose to confirm in M5. Not executed | 2026-12-31 |
| POST /page=ajax3/a=markread/tgid=(ids)/chk=(token), POST /page=ajax3/a=tgmove/tgid=(id)/dest=(folder)/chk=(token). GET /page=ajax5/a=addrecip?toline=(text), GET /page=ajax5/a=masstgreport/tgid=(n) with optional tgcat=recruit, GET /page=ajax5/a=tgreportexpand/tgid=(n)/code=(n) | internal | First-party JS fetched 2026-12-31 | Logged-in session plus chk token where present | Not published. Apply Script Rules limits until verified | Observed in source; not executed. Sending telegrams stays on the Telegrams API | 2026-12-31 |
| GET /page=ajax2/a=cardauction/cardid=(n)/season=(n)/t=(n). POST /page=ajax3/a=junkcard/card=(n)/season=(n) with localid | internal | First-party JS fetched 2026-12-31. Junkcard path also confirmed in the RCES deck userscript | Logged-in session plus localid for junkcard | Script Rules: any Trading Card action is restricted. Manual only, one at a time | Observed in source; not executed | 2026-12-31 |
| POST /page=ajax3/a=setendo/id=(n)/v=-1, 0, or 1 (dispatch endorsement). POST /page=ajax3/a=finalize_challenge/gid=(n). POST /page=ajax3/a=gensec-vote with localid, id, gensec-vote, optional reason | internal | First-party JS fetched 2026-12-31 | Logged-in session plus localid where present | Not published. Confirm Script Rules classification (restricted vs non-restricted) before implementation | Observed in source; not executed | 2026-12-31 |

## Requirements confirmed from docs

Confirmed in M0 on 2026-12-31 from the official API documentation, with live smoke tests the same day.

- User-Agent requirement: a custom informative User-Agent is mandatory on API requests. Requests without one return 403. The User-Agent must identify the tool. nstui must identify itself and the using nation. The exact string format is set in M2. The script= URL parameter is only a fallback for tools that cannot set a User-Agent (for example browser extensions). Live test: a=useragent echoed the sent User-Agent, and a=version returned API version 13.
- Official API rate limit: 50 requests per 30 second flush bucket, observed in the ratelimit-limit: 50 and ratelimit-policy: 50;w=30 response headers on 2026-12-31. Do not hardcode the limit. Read RateLimit-Policy, RateLimit-Limit, RateLimit-Remaining, and RateLimit-Reset headers and honor Retry-After when blocked. Many shards in one request still count as one request. Repeated hits can trigger a lockout of 15 minutes or more. Back off on 429 and on server errors. Never retry in a tight loop.
- Official API auth: private shards and commands require HTTPS plus X-Pin, X-Password, or X-Autologin. Successful authentication returns X-Pin. Reuse the X-Pin for bursts of requests because rapid password or autologin logins return 409. A new login invalidates the previous session.
- API versioning: pin requests with the v parameter. Only the two most recent versions are supported. Current documented and live version on 2026-12-31 is 13. Recheck before M2 and M4.
- HTML site Script Rules (non-API tools only, read in full in M0): prefer the API. Where the API covers a feature, HTML targeting of that feature is forbidden. Tools must identify themselves by User-Agent if possible, otherwise by the script= parameter. User-initiated HTML requests must add userclick with a Unix timestamp. Automatic HTML requests are limited to 10 per minute (1 per 6 seconds). Manual requests are one deliberate click per request, with no queuing or delaying, and the next request waits for the complete response including redirects (simultaneity rule).
- Script Rules prohibited actions (never through HTML, manual or automatic, and no tool assistance): creating a nation, answering or dismissing an issue, sending a telegram. Use the official API for issues and telegrams.
- Script Rules restricted actions (manual only, one request at a time): posting messages, suppression actions, region moves, endorsements, bans and ejects, anything that generates a Happenings line in a region, the WA, or other nations, forum requests as the logged-in user, any Trading Card action, special-event mini-game commands, and loading the Reports page. Confirm the classification of each internal endpoint in the inventory before any implementation.
- Open questions carried forward: authenticated form fields for region control, settings, telegrams, change region, and UN status are unverified because no test session was available in M0. Internal endpoint rate limits are not published by the site. Whether /cgi-bin/endorse.cgi accepts an action value other than endorse is unverified.
- M2 recheck (2026-12-31): live `a=version` still returned 13, and live `a=useragent` echoed the nstui User-Agent. The client pins `v=13` by default on api.cgi requests (`ApiVersion::CURRENT`) and never duplicates an existing `v` parameter. Rate limiting is implemented from the `RateLimit-*` headers plus `Retry-After` (and `X-Retry-After`, used by the Telegrams API). No limit value is hardcoded.
- M4.2 recheck (2026-12-31): live `a=version` returned 13 through the app's own worker path (built debug binary under a pty, `v` key, no nation segment in the User-Agent). The footer showed "Waiting: Checking API version. Esc cancels." then "NationStates API version 13.". Two live requests were made in total, both public and unauthenticated. The pin stays at 13.
- M4.3 recheck (2026-12-31): live public requests confirmed the region summary shards (`region=the_north_pacific&q=name+delegate+embassies+factbook+flag+officers+tags`), region happenings, the world summary (`q=numnations+numregions+newnations+featuredregion+lasteventid`), and `q=regionsbytag;tags=gargantuan`. Findings: `regionsbytag` with no `;tags=` returns an empty `WORLD`, so a caller must supply tags; a tag value with a space works both as `%20` and as `+`; `happenings;limit=3` on a region returned 10 events, so the limit did not apply to that request and the parser accepts whatever the server returns. The region summary carried the RateLimit-* headers (limit 50, policy 50;w=30). No nation-specific call was made, and the User-Agent carried no nation segment.
- M4.1 recheck (2026-12-31): live `a=version` returned 13 again, and the response carried the RateLimit-* headers (limit 50, policy 50;w=30). The sandbox User-Agent for that single check used a placeholder nation name, which is not a real nation (see DECISIONS.md). No nation-specific live call was made in M4.1.
- User-Agent format set in M2: `nstui/<version> (https://github.com/ianthella/nstui; nation: <normalized-nation>)`, with the nation segment omitted before a nation is configured.
- Authentication helpers implemented in M2: `X-Pin`, `X-Password`, and `X-Autologin` headers from in-memory credentials, with capture of `X-Pin` and `X-Autologin` from login response headers. No authenticated live call has been made (no test session was available).

## Architecture

Defined in M1 (2026-12-31), updated in M3. The layout below matches the repository. Modules are empty stubs until their milestone (api areas in M4 and M5, update in M6).

- `src/main.rs`: entry point. No arguments starts the TUI shell (M3). `--version` and `-V` print the version. Any other argument exits 2. Without a terminal on stdin or stdout it prints a one-line error and exits 2. `src/lib.rs` exposes the library modules.
- `src/app/`: application state and event handling (M3). Pure state transitions: screens, navigation, the first-launch prompt, footer status, and wait state with a cooperative cancellation flag. Actions in, effects (quit, save config) out. No terminal code, no I/O.
- `src/ui/`: rendering and input (M3, worker wiring in M4.2). `terminal` submodule owns setup and restore (raw mode, alternate screen, mouse capture, panic hook plus drop guard, because the release profile uses panic = "abort"). The event loop polls input with a 100 ms timeout and never blocks on work. From M4.2 it owns one `Worker` and one shared `OfficialClient`: `Effect::CheckVersion` records a wait and spawns `jobs::version_job`, `apply_completion` ends the wait by id and shows the outcome, and workers are cancelled and joined before the terminal is restored. Colors: cyan accent header and status, dark gray muted hints and borders, white on dark gray for the selected nav row, yellow for a wait, red bold for an error status.
- `src/api/official/`: official endpoints (M4). M4.1 modules: `query` (Scope, RegionName, ShardList, shard_url), `version` (a=version parser), `nation` (NationSummary parser), `xml` (flat element reader, entity decoding), `error` (ParseError). M4.2 module: `jobs` (the shared `OfficialClient` and `version_job`, the first request that runs on a worker thread). M4.3 modules: `region` (RegionSummary, Officer, Happening, and the region and world happenings parsers) and `world` (WorldSummary, RegionsByTag). `query` now also builds typed shard parameters (`ShardSpec`), so `regionsbytag;tags=...` and `happenings;limit=...` can be requested; `xml` also reads repeated elements, one level of nesting, attributes, CDATA, and numeric character references.
- `src/worker/`: worker threads (M4.2). `WaitId` and `CancellationToken` newtypes, `Job<T>`, `JobOutcome<T>` of `Done`, `Failed`, or `Cancelled`, and a `Worker<T>` that starts one named thread per job, reports completions over a channel, reaps finished threads, and cancels and joins the rest on shutdown and drop. No HTTP and no terminal knowledge. The event loop drains completions before each draw and drops any whose `WaitId` is no longer current.
- `src/api/unofficial/`: unofficial endpoints (M5).
- `src/api/internal/`: internal endpoints (M5).
- `src/api/mod.rs`: declares the three API areas. Each area is its own module behind a clear boundary.
- `src/http/`: core client (M2, cancellable path in M4.2). `Client::execute_cancellable` checks a `CancellationToken` before each attempt and in 50 ms slices during rate limit and backoff sleeps, returning `HttpError::Cancelled`. Submodules: `client` (execute loop, version pinning), `transport` (trait plus ureq over rustls), `user_agent`, `auth` (nation name and in-memory credentials), `rate_limit` (header-driven limiter), `backoff` (retry delays with jitter), `cache` (bounded in-memory GET cache with conditional revalidation), `request`, `response`, `error`, `http_date`.
- `src/config/`: config file load and save (M3). Plain key=value format, hand-written parser, typed errors with line numbers, atomic save through a temporary file. A missing file loads as defaults (which triggers the first-launch prompt). Secret keys are rejected.
- `src/update/`: update check, download, verification, swap (M6).
- `tests/fixtures/`: recorded responses for tests (M2 onward). M2 recorded `version.txt`, `useragent.txt`, `world_numnations.txt`, and `nation_testlandia.txt` from the live API on 2026-12-31, keeping only the status line, content type, and rate limit headers. M4.3 recorded `region_the_north_pacific.txt`, `region_happenings.txt`, `world_summary.txt`, and `world_regionsbytag.txt` the same way.

Build and test commands are in HANDOFF.md.

## Benchmarks

None yet. Record measurements with the method used.

## Binary size

Record at each release. Method: `cargo build --release --locked`, then the byte size of `target/release/nstui`. The release profile strips symbols.

- 2026-12-31, M1 skeleton (`--version` only), Linux x86_64, Rust 1.85.1 (Debian system toolchain): 330,160 bytes. Windows target not built in M1 because no Windows target is installed in the sandbox. The first Windows size is recorded in M7.
- 2026-12-31, M2 (Linux x86_64, Rust 1.85.1 rustup toolchain): `target/release/nstui` is 321,944 bytes. The binary still handles only `--version`, so the HTTP code is not linked into it yet and this number does not show the HTTP dependency cost. A temporary probe binary that called the client measured 1,743,304 bytes (built from an example file, measured, then removed before commit). The first linked application size, and the Windows size, are recorded in M7. A full `cargo update` is not safe on the Rust 1.85 pin: `idna_adapter` is held at 1.2.0 in Cargo.lock (see DECISIONS.md).
- 2026-12-31, M3 (Linux x86_64, Rust 1.85.1 rustup toolchain): `target/release/nstui` is 621,104 bytes. This is the first linked application size with the TUI shell (ratatui and crossterm linked, `--version` still works), measured with `cargo build --release --locked` in 8m 31s in the sandbox. The HTTP client code is still not linked into the binary, because no endpoint calls it yet; M4 wires it in and the size will rise toward the M2 probe figure. The first full size including HTTP, and the Windows size, are recorded in M7. `instability` is additionally held at 0.3.10 in Cargo.lock (see DECISIONS.md, M3).
