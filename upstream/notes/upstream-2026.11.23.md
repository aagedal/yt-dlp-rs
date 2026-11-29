# Upstream update to 2026.11.23

Previous baseline: release tag `2026.10.26`,
`f264a6cbd1f630894da0f368df00f8aae50140e0`. Target: release tag `2026.11.23`,
`6f73a8d1664a58cdef8c25f01ffb5ab9cf730408`. `tools/upstream_report.py`
lists 37 intervening commits across 67 changed files; each commit and unmapped
file is classified below.

| Commit | Subject | Classification |
| --- | --- | --- |
| `34ea29166` | [build] Use `macos-15-intel` runner for `macos` builds (#17944) | Build/CI only. Not applicable. |
| `0b8f7258b` | [misc] Use `ini_options` table for pytest config (#17952) | Python pytest config only. Not applicable. |
| `b77c9304e` | [ci] Run required checks on all branches (#17953) | CI only. Not applicable. |
| `b3b18f8fc` | [build] Remove temporary cooldown exceptions (#17936) | Build config only. Not applicable. |
| `412e7f0a4`, `9cd944f34`, `f38fb253b` | [build] Update dependencies / Bump pyinstaller (#17990, #18065, #18067) | Python packaging pins and `uv.lock` only; `yt-dlp-ejs` stays `0.8.0`, so `vendor/ejs` is unchanged. Not applicable. |
| `ee2559128` | [ie/youtube] Fix `web_embedded` client policies and deprioritize (#18051) | Ported: `web_embedded` applies `WEB_PO_TOKEN_POLICIES` (`src/extractor/youtube/innertube.rs`), and `_DEFAULT_AUTHED_CLIENTS` orders `tv_samsung` before `web_embedded` and `web` (`src/extractor/youtube/watch.rs`). Fixtures: `youtube-auth`, `youtube-pot`, `youtube-playability`, `youtube-dumps`. |
| `6c6d09761` | [ie/youtube] Fix post-live fragment generation (#18058) | Ported: `head_seqnum` reads `X-Head-Seqnum` even on HTTP >= 500 (`src/extractor/youtube/live.rs`). Fixture: `youtube-post-live`. |
| `fcfd814ff` | [ie/youtube] Do not truncate post-live streams (#18059) | Ported: `post_live_fragments` yields `0..=last_seq` without dropping the final two fragments (`src/extractor/youtube/live.rs`). Fixture: `youtube-post-live`. |
| `c8dfd5776` | [ci] Update 2 actions in 2 workflows (#17991) | CI only. Not applicable. |
| `d432ab874` | [utils] `random_user_agent`: Bump version range 145-151 => 151-157 (#17930) | Ported (`src/cli.rs`, `tests/sections.rs`, `docs/COMPATIBILITY.md`). |
| `5aecc65a2` | [ie/youtube] Improve `post_live` status information (#18063) | Ported: `post_live` logs the two-line `to_screen` message instead of debug (`src/extractor/youtube.rs`). Fixture: `youtube-post-live`. |
| `8f9e23a47` | [ie/facebook] Detect age-restricted content (#18055) | Ported: `is_age_gated()` scans `data-sjs` payloads and raises login required (`src/extractor/facebook.rs`). Fixture: `facebook`. |
| `e6275c2b7` | [ie/twitter:spaces] Fix extractor (#17962) | Ported: `TwitterSpaces` matches 13+-char IDs, queries `zm3JmUpYWDXIUsf_33-ZrA/AudioSpaceById`, and reads `core`/`avatar` creator fields (`src/extractor/twitter.rs`). Fixture: `twitter`. |
| `2d596f488` | [docs] Add third party license for c-ares (#18075) | Upstream license docs/generator only. Not applicable. |
| `01c58db00` | [ie/screenrec] Fix extractor (#18087) | Ported: rewritten `src/extractor/screenrec.rs` extracts `clip_id`/`live_id` from `var vars`/`var params` via `js_to_json`, fetches WebVideoCore `xmlClipPath` XML, falls back to `og:image`, and preserves `ext=None` media-playlist extensions. Fixture: `screenrec`. |
| `49b0a3fc7` | [ie/arte] Fix subtitles extraction (#17675) | Ported: matches `[_-]MAL[._-]` instead of `-MAL.m3u8` (`src/extractor/arte.rs`). Fixture: `arte`. |
| `f66c9c725` | [ie/youtube] Fix live adaptive formats with `dashy` extractor-arg (#18092) | Ported: skips `dashy` fragment splitting and chunk-size override for `is_from_start` formats (`src/extractor/youtube/streams.rs`). Fixture: `youtube-live-from-start`. |
| `7940e14e3` | [ie/youtube] Add `ios_producer` player client (#17866) | Ported: adds `ios_producer` client (`92`, priority `0`) in `src/extractor/youtube/innertube.rs` and appends `web_embedded` (with JS runtime) and `ios_producer` (unauthenticated) on `made for kids` failures (`src/extractor/youtube/watch.rs`). Fixture: `youtube-playability` (`MadeForKid1`). |
| `4adbf698d`, `28b379d66` | [docs] Add new site support / student project policy (#18086, #18093) | Upstream docs and issue/PR templates only. Not applicable. |
| `91361cca6` | [ie/la7play.it] Fix extractor (#17978) | Outside current scope: `yt_dlp/extractor/la7.py` is unmapped and not ported in `yt-dlp-rs`. |
| `38a5fb16d` | [ie/servus] Fix extractor (#17768) | Ported: updated `_VALID_URL`, redirect-URL re-match, Next.js v13 flight data `featuredCollectionCards` extraction, and Red Bull `api-player.redbull.com/tv` API (`src/extractor/servus.rs`). Fixture: `servus`. |
| `79a40f7ba` | [ie/thechosen] Support URLs with non-numeric IDs (#18109) | Ported: ID pattern widened to `[\w-]+` (`src/extractor/thechosen.rs`). Fixture: `thechosen`. |
| `bd9f2b877` | [ie/drtv] Fix extractor (#17980) | Ported: requires item path ID and extracts `season_id` inside item fields with string-only `seasonId` fallback (`src/extractor/drtv.rs`). Retired `tests/fixtures/sites/drtv/upstream.patch` (merged upstream). Fixture: `drtv`. |
| `0107be441` | [ie/drtv] Fix timestamp extraction (#15525) | Ported: extracts `timestamp` from `AvailableFrom` instead of `release_timestamp` from `BroadcastTimeDK` (`src/extractor/drtv.rs`). Fixture: `drtv`. |
| `a38fc9a11` | [ie/facebook] Improve error messages (#18083) | Ported: checks `c_user`/`xs` cookies to distinguish logged-in `No video found` from the logged-out login/cookie hint (`src/extractor/facebook.rs`). Fixture: `facebook`. |
| `4b91f5d70` | [ie/twitter] Rework broadcast extraction (#18111) | Ported: removed `src/extractor/periscope.rs` and Periscope registrations (`Periscope`/`PeriscopeUser`); reworked `TwitterBroadcast` (`i/broadcasts/ID`) to use GraphQL `BroadcastQuery` and `x.com`; added `TwitterEvent` (`twitter:event`, `i/events/ID`); added `format_local_datetime_tz` (`src/dates.rs`). Fixture: `twitter`. |
| `1507b2693` | [utils] `find_xpath_attr`: Support quotes in attribute values (#17857) | Not applicable / already safe: Rust XML helpers compare attribute values via `roxmltree`'s `.attribute(key) == Some(val)` rather than XPath string interpolation. |
| `fa9a87158` | [ie/youtube] Use `tv` as default `player_js_variant` (#18124) | Ported: `DEFAULT_PLAYER_JS_VARIANT = "tv"` (`src/extractor/youtube/watch.rs`). Fixtures: `youtube-js`, `youtube-client-args`, `youtube-playability`, `youtube-dumps`, `tests/cache.rs`. |
| `b2e6bb0dd` | [ie/youtube] Apply temporary STS workaround (#18126) | Ported: truncates `ytcfg["STS"]` to the first 5 digits (`src/extractor/youtube/watch.rs`). Fixture: `youtube-client-args` (`LongStsVid1`). |
| `f31e4c27a` | [ie/youtube] Make STS workaround effective for `web` client (#18129) | Ported: `skipped_webpage_data()` always skips `"player_response"` so `web` fetches its player response from InnerTube with the truncated STS (`src/extractor/youtube/watch.rs`). Fixtures: `youtube-auth`, `youtube-pot`. |
| `6859de80b` | [ie/youtube] Temporarily remove `web` from default clients (#18131) | Ported: `DEFAULT_CLIENTS = ["tv_samsung", "visionos"]` (`src/extractor/youtube/watch.rs`). |
| `3b737b81c` | [ie/duoplay] Fix extractor (#18119) | Ported: session host updated to `sts.euddn.net`, integer audio `quality` parsed from `format_id`, and `_vo.m3u8` flagged with `acodec = "none"` (`src/extractor/duoplay.rs`). Fixture: `duoplay`. |
| `696c0673e` | [cleanup] Misc (#18097) | Upstream docs/changelog/comments only. Not applicable. |
| `6f73a8d16` | Release 2026.11.23 | Version, changelog and supported-sites list only. Updated `src/cache.rs` `UPSTREAM_VERSION`, `tests/cache.rs`, `tests/fixtures/sites/wikimedia/`, and regenerated `src/data/extractor_keys.tsv`, `src/extractor/url_literals.rs`, and `docs/SITES.md`. |

## Unmapped upstream files

- `yt_dlp/extractor/la7.py` (`91361cca6`): unported extractor; outside current scope.
- `.github/**`, `CONTRIBUTING.md`, `CONTRIBUTORS`, `Changelog.md`, `Makefile`,
  `README.md`, `THIRD_PARTY_LICENSES.txt`, `bundle/requirements/**`,
  `devscripts/generate_third_party_licenses.py`, `pyproject.toml`,
  `supportedsites.md`, `uv.lock`: upstream CI, packaging, release metadata, and
  documentation only; not applicable.

## Verification

- Every saved site fixture (all 704 directories, 4,130+ cases) was re-checked
  against the target checkout `6f73a8d1664a58cdef8c25f01ffb5ab9cf730408`.
  Outside the ported extractors above, upstream output was unchanged (with
  `tests/fixtures/sites/nfl/token.json`'s `expiresIn` refreshed from
  `2026-10-31` to `2100-01-01` so the fixture token does not expire).
- `capture_cli_contract.py`, `capture_info_order.py`, `capture_jsinterp.py`,
  `capture_js_to_json.py`, `capture_json_ld.py`, and all runnable `compare_*`
  tools matched pinned upstream `2026.11.23`.
- `tools/extractor_tiers.py --survey --upstream .upstream/yt-dlp` confirmed 909
  of 1,751 upstream listing entries, 0 broken-flag mismatches, 0 removed
  extractors still registered, exact `--list-extractors` order, and 0
  `--extractor-descriptions` differences.
- The global baseline, `PINNED_UPSTREAM`, generated tables
  (`src/data/extractor_keys.tsv`, `src/extractor/url_literals.rs`,
  `docs/SITES.md`), `vendor/ejs/manifest.json`, and fixture `upstream_commit`
  fields now name `6f73a8d1664a58cdef8c25f01ffb5ab9cf730408` (with the updated
  challenge vector hash in `tools/test_ejs_assets.py`).

Caveat: `compare_ejs.py` and `compare_youtube.py`'s signature step require the
pinned Deno 2.9.7 (only 2.9.8 was installed); `yt-dlp-ejs` (`0.8.0`) and
upstream's `jsc` package are byte-identical between `2026.10.26` and
`2026.11.23`.
