# Task 56 — import_asset by URL; 24 MiB assets (FB-8)

**Source:** item 8 of the [Task 46](46-feedback-phase4-feature-backlog.md) feature backlog (FB-8).
**Status:** Implemented on `feat/agent-feedback-backlog` (lead review pending). See "Result".
**Owned scope:** `crates/server`: `src/url_fetch.rs` (+ `url_fetch/address.rs`, `url_fetch/policy.rs`, `url_fetch/tests.rs`), `src/domain/import.rs`, `src/schemas/import.rs` (+ `tests.rs`), `src/schemas.rs` (two resource-list descriptions, for bytes), `src/state.rs`, `src/lib.rs`, `src/startup.rs`, `src/startup/options.rs`, `src/main.rs`, `src/jobs/shared_tests.rs` (config literal), `tests/import_url.rs`, `tests/import_url_proxy.rs`, `tests/url_support/`, `Cargo.toml` (+ `Cargo.lock`); `crates/scene-input/src/model.rs` (cap constant); `crates/storage` size messages (`asset_import.rs`, `inbox.rs`), `signature_matches` made public (`assets.rs`, `lib.rs`), storage tests touching the cap; docs `SERVER.md`, `SERVER-OPERATIONS.md`, `GETTING-STARTED.md`, `BACKUP.md`, `FONTS.md`, `NATIVE-RUNTIME.md`, `KUBERNETES.md`, `crates/storage/README.md`; `tasks/46`; `docs/agents/LOG.md`.
**Workspace:** `feat/agent-feedback-backlog` (one PR with the other Task 46 items); the lead commits and pushes.
**Authority:** code, tests and docs on the branch; temporary data roots and a 127.0.0.1 test server only; no internet access in tests.

## Goal

Agents import an image or font from a public https URL in one `import_asset` call, without
filesystem access to the project inbox; assets may be up to 24 MiB.

## Decisions (decided by the lead; open to revision)

- **D1** `url` is an `import_asset` source only; `import_assets` items reject it (one schema property in `tools/list` instead of two; no call holding up to 50 slow downloads).
- **D2** https only; plain http only under the test-only loopback switch. Any port. URL at most 2,048 characters; userinfo rejected.
- **D3** Up to 3 redirects (301/302/303/307/308), each hop re-validated (scheme, IP literal, DNS vetting). The final status must be 200.
- **D4** A host is rejected if any resolved address is blocked.
- **D5** Timeouts: connect 10 s, total 30 s for all hops plus the body. At most 4 concurrent URL downloads per server (semaphore; waiting counts against the total).
- **D6** `MAX_ASSET_BYTES` = 24 MiB, fixed. It is the largest cap whose base64 form (32 MiB) fits every downstream budget: 40 MiB embedded-font CSS (`jobs/export_fonts.rs`), 48 MiB export job and Chromium worker line budget, `fagent_text::MAX_FONT_BYTES` (32 MiB), the paint-core 64 MiB image cap. 32 MiB was rejected (a 32 MiB font breaks the Chromium export CSS budget). Not configurable because the constant also guards reads (PostgreSQL binary query, SQLite `read_asset`, image sizes, bundle validation): lowering it later would make stored assets unreadable, and bundles must import on any server. base64 stays at 10 MiB (15 MiB body cap). Unchanged: 64 MiB import total, 128 MiB bundle archive, 40 Mpx pixel budget, viewer font upload 10 MiB.
- **D7** Operator kill switch `--url-import on|off` / `FAGENT_URL_IMPORT` (also `1`/`0`, `true`/`false`; empty is the default), default on; anything else stops startup. Test escape `Config.url_import.allow_loopback` (default false, Rust-only: no flag, environment variable or MCP field).
- **D8** Idempotency unchanged: replay hashes content. A retry re-downloads; changed remote bytes under the same key → `IDEMPOTENCY_KEY_REUSED`; a failed re-download fails the retry.
- **D9** Errors (field `url`): `URL_REJECTED` (policy), `URL_FETCH_FAILED` (DNS, connect, TLS, timeout, non-200), `VALIDATION_FAILED` for size (`url`) and signature mismatch (`mediaType`). Messages never echo the URL path or query (they may hold tokens).
- **D10** Dependency: `reqwest` 0.12 (already locked as a dev-dependency) becomes a normal dependency of `fagent-server` with default features off and `rustls-tls-webpki-roots`: no native-tls/OpenSSL, no gzip/brotli decoding, no HTTP/2, no cookie store, no system proxy. webpki roots rather than native roots because the Docker runtime image has no CA bundle or libssl. New lock entry `webpki-roots` (CDLA-Permissive-2.0, data only; needs an occasional `cargo update`).

**Earlier decision reversed.** `docs/SERVER-OPERATIONS.md` said the server never downloads URLs (SSRF risk; the loopback MCP client downloads into the inbox). Scheduling FB-8 reverses it because remote or sandboxed agents without filesystem access cannot reach the inbox. That was a documented decision, not an entry in `docs/REJECTED-APPROACHES.md`.

**Alternatives.** Keep the status quo (above). Use hyper, hyper-util and hyper-rustls directly (all locked): full control, but hand-written redirect, timeout and connector code, while reqwest's `dns_resolver` hook gives the same protection with less code.

## Security

- Schemes: https (http only with `allow_loopback`). `file`, `ftp`, `data` and all others are rejected before any I/O, as are credentials in the URL and URLs over 2,048 characters.
- Blocked IPv4: 0/8, 10/8, 100.64/10 (CGNAT), 127/8, 169.254/16, 172.16/12, 192.0.0/24, 192.0.2/24, 192.88.99/24, 192.168/16, 198.18/15, 198.51.100/24, 203.0.113/24, 224/4 (multicast), 240/4 (reserved and broadcast).
- IPv6: only 2000::/3 is allowed, minus 2001::/23, 2001:db8::/32, 2002::/16 and 3fff::/20. So ::, ::1, fe80::/10, fc00::/7, ff00::/8, ::ffff:0:0/96 (IPv4-mapped), 64:ff9b::/96 and ::/96 are all blocked. `allow_loopback` adds only 127/8 and ::1.
- The URL's own IP literals (including WHATWG decimal, hex and octal forms, which `url` normalises) are vetted before connecting, on the argument and on every redirect target: the connector skips the resolver for literals. Names resolve once per hop in the client's resolver and the connection uses only those vetted addresses (no second lookup, no DNS rebinding window). Connection pool idle is 0.
- `.no_proxy()`: `HTTP(S)_PROXY`, `ALL_PROXY` and system proxies are ignored. No cookie store; no `Authorization`, `Cookie` or `Referer` header on any hop. Fixed `User-Agent: fagent-asset-import`, `Accept` limited to the six asset types, `Accept-Encoding: identity`; any other `Content-Encoding` is rejected.
- The byte cap is enforced while streaming: a `Content-Length` over the cap is rejected before reading; a body without one aborts at the first chunk crossing the cap.
- `Content-Type`: absent, `application/octet-stream`, or the declared `mediaType` or a listed alias (`image/jpg`, `image/pjpeg`, `font/sfnt`, `application/font-sfnt`, `application/x-font-ttf`, `application/x-font-truetype`, `application/x-font-otf`, `application/x-font-opentype`, `application/vnd.ms-opentype`, `application/font-woff2`). Anything else (`text/html`, `image/svg+xml`, …) is rejected. The signature is checked against `mediaType` after the first 64 bytes (or at the end of a shorter body) and the download aborts on a mismatch; storage checks again.
- With `--host 0.0.0.0` the feature stays on by default. The address blocks cover cluster networks only when those sit in the refused ranges (private, CGNAT, link-local, IPv6 outside global unicast, and the rest listed in `docs/SERVER.md`); a cluster on public IPv4 space or global IPv6 addresses is reachable, so its operators restrict server egress with a NetworkPolicy or set `FAGENT_URL_IMPORT=off`, as do operators who forbid outbound traffic.

## Acceptance criteria

1. Fetching from the local test server (`allow_loopback`) imports a PNG with width/height; the result matches a base64 import of the same bytes; the same key with base64 replays.
2. With the default config each of these returns `URL_REJECTED` with no request reaching the test server (hit counter 0): `https://127.0.0.1:P/`, `https://localhost:P/`, `https://[::1]:P/`, `https://0.0.0.0/`, `https://10.1.2.3/`, `https://172.16.0.1/`, `https://192.168.1.1/`, `https://169.254.169.254/`, `https://100.64.0.1/`, `https://224.0.0.1/`, `https://255.255.255.255/`, `https://[fd00::1]/`, `https://[fe80::1]/`, `https://[ff02::1]/`, `https://[::ffff:127.0.0.1]/`, `https://[64:ff9b::a00:1]/`, `https://2130706433/`, `https://0x7f.1/`.
3. `http://example.com/a.png`, `ftp://…`, `file:///etc/hosts`, `data:…` and `https://u:p@example.com/a.png` are `URL_REJECTED` before DNS (unit test with a panicking lookup).
4. A resolver answer with one public and one private address is rejected; a fake resolver mapping `assets.test` to 127.0.0.1 (`allow_loopback`) is called once per hop and the request reaches the test server.
5. A redirect to `http://10.0.0.1/` is `URL_REJECTED`; a 4-redirect chain is `URL_REJECTED`; a 3-redirect chain succeeds; an https→http downgrade is rejected.
6. A cookie set on hop 1 is not sent on hop 2; no `Authorization` or `Cookie` header ever reaches the test server.
7. `Content-Length` 24 MiB + 1 is rejected without reading the body; a chunked body over 24 MiB aborts with at most cap + one chunk read.
8. `text/html`, `image/svg+xml` and `Content-Encoding: gzip` are `URL_REJECTED`; JPEG bytes declared `image/png` are `VALIDATION_FAILED` (`mediaType`) and abort early.
9. A response stalled past the total timeout (test config 1 s) returns `URL_FETCH_FAILED` within about 2 s; 404 returns `URL_FETCH_FAILED` naming the status.
10. `HTTP(S)_PROXY` set in the test process does not change behaviour.
11. `url_import.enabled=false` → `URL_REJECTED`; `--url-import`/`FAGENT_URL_IMPORT` parse on/off/1/0/true/false, empty = default on, anything else stops startup; no flag, variable or MCP field sets `allow_loopback`.
12. `import_assets` items with `url` fail at `items[i].url`; `import_asset` with `url` plus another source fails as before.
13. Assets of exactly 24 MiB import via path, copy and url and round-trip through bundle export/import (SQLite); 24 MiB + 1 is rejected at path, url and bytes; PostgreSQL resources tests pass with the new cap (when a temporary database is available).
14. `tools/list` ≤ 32,768 B and the discovery workflow < 105,000 B, and neither total grows; before/after bytes recorded; every trim keeps the same information.
15. `cargo tree -p fagent-server -e normal -i native-tls` and `-i openssl-sys` find nothing.

## Verify

```sh
cargo fetch   # once, adds webpki-roots; then offline
cargo test -p fagent-server --lib url_fetch
cargo test -p fagent-server --lib schemas::import
cargo test -p fagent-server --bin fagent-server url_import
cargo test -p fagent-server --test import_url --test import_url_proxy --test import_inbox --test import_many --test import_copy --test tool_schemas -- --test-threads=2
cargo test -p fagent-server --test tools_budget --test discovery_workflow -- --nocapture
cargo test -p fagent-storage --test import_assets --test assets --test bundle_archive --test bundle_roundtrip --test bundle_database -- --test-threads=2
cargo test -p fagent-scene-input
# PostgreSQL only with a temporary database (scripts/task19-check.sh):
cargo test -p fagent-server --test postgres_import_inbox; cargo test -p fagent-storage --test postgres_resources
cargo clippy --no-deps -p fagent-server -p fagent-storage -p fagent-scene-input --all-targets -- -D warnings
cargo fmt --all --check
cargo tree -p fagent-server -e normal -i native-tls; cargo tree -p fagent-server -e normal -i openssl-sys
scripts/check-public-content.sh
```

Out of scope: URLs in `import_assets`; viewer or HTTP API URL import (the fonts route stays base64-only); raising the 15 MiB body cap, base64 or viewer font limit (10 MiB), the 64 MiB import total, the 128 MiB bundle archive or the 40 Mpx pixel budget; SVG or HTML downloads; HTTP/2; caching remote downloads; a configurable cap.

## Result

Implemented 2026-11-30 on `feat/agent-feedback-backlog` (lead review pending).

- **Code.** `url_fetch.rs` (fetcher, vetting resolver, redirect loop, capped reader), `url_fetch/policy.rs` (URL, hop and header checks, error constructors), `url_fetch/address.rs` (address blocks). `domain/import.rs` resolves `url` into bytes before the storage task, so storage, replay hashing, history and bundles are unchanged. `--url-import` / `FAGENT_URL_IMPORT` in `startup/options.rs`; the startup log prints `URL import: on|off`.
- **Deviations from the plan.** (1) `import_assets` needs no code for `url`: MCP validates every call against the published item schema, which has no `url`, so the error is `INVALID_REQUEST` at `items[i].url`. (2) No `pattern` on `url` in either schema: a wrong scheme is the server's `URL_REJECTED` (AC 3), and the published and strict shapes must stay equal. (3) The proxy test (AC 10) is its own test binary (`tests/import_url_proxy.rs`) because proxy variables are process-wide. (4) The fake-resolver tests (AC 3, 4) are unit tests in `url_fetch/tests.rs`: the resolver hook is crate-private. (5) Redirects to localhost under the default config cannot be reached offline (the first hop is already refused); `check_hop` is unit-tested with the default policy instead. (6) The lock gained more than `webpki-roots`: reqwest's weak `quinn?/ring` and similar features list `quinn`, `quinn-proto`, `quinn-udp`, `lru-slab`, `rand_pcg`, `rustc-hash` 2 and `web-time` in `Cargo.lock`, but none is built (`cargo tree -e normal -i quinn` is empty).
- **Bytes (AC 14).** `tools/list` 32,413 B before and after; discovery workflow 104,998 B before and after. The `url` property adds 41 B; offsets, wording only: `import_asset` description (−5 net after adding the url, 24 MiB and base64 10 MiB text; "No URLs." dropped as now false), `import_assets` description (−5: "atomic revision", "+ commit fields", "but url" added), `list_assets` (−22) and `list_fonts` (−9) descriptions reworded with the same facts.
- **Verify.** Passed: `cargo test -p fagent-server --lib url_fetch` (13), `--lib schemas::import` (3), `--bin fagent-server url_import` (1); `--test import_url` (7), `import_url_proxy` (1), `import_inbox`, `import_many`, `tool_schemas`; `tools_budget` and `discovery_workflow`; storage `import_assets`, `assets`, `bundle_archive`, `bundle_roundtrip` (new 24 MiB round trip), `bundle_database`, `inbox_assets`; `cargo test -p fagent-scene-input`; clippy `--no-deps -D warnings` on the three crates (all targets; plain clippy stops at the known `paint-vello/src/groups.rs` lint); `cargo fmt --all --check`; `scripts/check-public-content.sh`; `cargo tree -p fagent-server -e normal -i native-tls` and `-i openssl-sys` print nothing. `import_copy` fails only in its Chromium render step (`WORKER_UNAVAILABLE`), as on `main`. A partial run of all three crates (stopped where `notes.rs` hung in a Chromium prerender wait) had 417 passed and 20 failed, all in Chromium render paths. Not run: the PostgreSQL tests (no temporary database here; they compile under clippy `--all-targets`). New tests were checked to fail without their change where practical (the proxy test fails without `.no_proxy()`; the 24 MiB tests fail at the old cap).
- **Review round 1.** An unknown `projectId` now fails before any download (`project_meta` pre-check). A replay pre-check by idempotency key was not added: the stored result is reachable only inside the backends' import transaction (SQLite and PostgreSQL), so it would need a new backend method, and returning it by key alone would skip the content comparison D8 defines; replay keeps re-downloading (D8, documented in `SERVER.md`). The body buffer is presized from Content-Length (at most the cap). System DNS lookups run on blocking threads that each hold one of four permits until `getaddrinfo` returns, so timed-out fetches cannot pile up lookups. Every Content-Encoding header must be identity and several Content-Type headers are refused. `SERVER.md` notes DNS64/NAT64 fail-closed and that the error code reveals whether an internal name resolves.
- **PR review round 1.** A stale `expectedRevision` and an idempotent replay are both resolved after the download, not before. Telling a stale request from a retry of a committed import needs the stored request hash, which covers the downloaded bytes and is reachable only inside the backends' import transaction; a revision pre-check by itself would turn a lost-response retry into `REVISION_CONFLICT`. A cheap fix needs a new backend method for key lookup on SQLite and PostgreSQL, so the behaviour is documented in `SERVER.md` instead: such a request fetches again, bounded by the size, time and concurrency limits. The Kubernetes note now says the address check covers cluster networks only when they sit in refused ranges.
- **Lock.** `Cargo.lock` gained unbuilt optional entries from reqwest's weak features (quinn, quinn-proto, quinn-udp, lru-slab, rand_pcg, rustc-hash 2, web-time); none is in the normal build (`cargo tree -p fagent-server -e normal -i quinn` is empty).
- **Open.** TLS is not exercised offline (tests use plain http under `allow_loopback`). Older servers reject bundles holding assets over 10 MiB. Peak memory is about four concurrent 24 MiB downloads. `webpki-roots` needs an occasional `cargo update`.
