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
