# Upstream update to 2026.12.12

Previous baseline: release tag `2026.11.23`,
`6f73a8d1664a58cdef8c25f01ffb5ab9cf730408`. Target: release tag `2026.12.12`,
`86991dfea6bcfd83eb25c29579026f60460aed13` (superseding `2026.12.06`,
`8e2116f51`). `tools/upstream_report.py` lists 78 intervening commits across
109 changed files (51 affected components, 46 unmapped files); each commit and
unmapped file is classified below.

| Commit | Subject | Classification |
| --- | --- | --- |
| `da452a569` | [utils] `remove_dot_segments`: Fix missing leading slashes (#17937) | Not applicable / already safe: Rust resolves URLs via the RFC 3986 `url` crate rather than upstream's custom `remove_dot_segments`. |
| `d305c58e7`, `7793ef4fa`, `5c5fdc15f`, `334598601`, `d72808cbc`, `01e0f23ea`, `d6100cdc3`, `bb55116bc`, `c404ebb1d`, `0a046790f` | Build, CI, docs, security policy, and Python dependency pins (#18158, #18105, #18155, #18098, #18145, #18099, #18239, #18238, #18243, #18240) | Upstream build/CI/docs/Python packaging only (note: `yt-dlp-ejs` 0.9.0 is tracked under `01e25cf59`). Not applicable. |
| `e59e80adb` | [utils] `LenientJSONDecoder`: Fix error reporting (#17840) | Ported: error snippet slice starts at `max(pos - 10, 0)` instead of wrapping negatively in `src/json.rs`. Fixtures: `ivideon`, `rte`, `bbc-pages`, unit tests. |
| `0dfab12e7` | [utils] `xpath_element`: Fix empty XPath list errors (#17841) | Not applicable: Rust XML helpers iterate over explicit element/attribute names rather than dynamic XPath lists. |
| `573de1547` | [utils] `PagedList`: Fix empty slices (#17843) | Not applicable / already safe: `src/extractor/paged.rs` already returns empty results for empty slice ranges. |
| `356d300e4` | [ie] Pass HTTP headers when checking formats (#17858) | Ported: `_check_formats` passes per-format `http_headers` via `is_valid_url_headers` in `src/extractor/mod.rs`. |
| `3a8032223` | [ie] Fix parsing of ISM timestamp and duration (#17862) | Ported: computes `stream_duration = duration * stream_timescale // timescale`, looks up next fragment `t` (`chunks.get(index + 1)` with `stream_duration` fallback), uses integer floor division `// repeat`, drops float `time_text` parsing, and stores `stream_duration` in `_download_params` (`src/extractor/ism.rs`). Fixture: `ism`. |
| `91171a9d1`, `457c0768e` | [utils] `random_user_agent`: Bump version range 151-157 => 152-158 => 153-159 (#18100, #18242) | Ported (`src/cli.rs`, `tests/sections.rs`, `docs/COMPATIBILITY.md`). |
| `3b969ea45` | [cleanup] Simplify exception reraising (#17810) | Python lint cleanup (TRY201) only. Not applicable. |
| `e53630e9d` | [pp/ffmpeg] Fix `ffprobe` debug label (#17783) | Not applicable: Rust does not emit upstream's `[debug] ffprobe command line` log line. |
| `c07411aa7`, `9370822e3`, `7b9efbd9a` | Deprecate `long_to_bytes`/`bytes_to_long`, `compat_etree_fromstring`, `encodeArgument` (#17630, #17625, #17621) | Python compat/deprecation shims only. Not applicable. |
| `7cc9b9b54` | [ie/niconico] Extract `heatmap` (#17512) | Ported: adds `download_comment_data`, `extract_heatmap`, and `comment_subtitles`, moves `duration` after `display_id`, populates `heatmap` and `subtitles` (`src/extractor/niconico.rs`; requesting inline comment subtitles remains an explicit native error). Fixture: `niconico` (`sm11`). |
| `99629786d` | [ie/whowatch] Rework extractor (#17217) | Outside current scope: `yt_dlp/extractor/whowatch.py` is unmapped and not ported in `yt-dlp-rs`. |
| `cb97503d9` | [ie] Consider byte ranges when deduplicating formats (#17923) | Ported: `remove_duplicate_formats` includes fragment `byte_range` (`offset`, `length`) in its dedup key (`src/extractor/steam.rs`). |
| `0e4dc0b04` | [utils] `js_to_json`: Fix line comment removal (#17845) | Ported: `//` line comments terminate at `\r`, `\n`, `\u{2028}`, `\u{2029}`, or EOF (`src/js_to_json.rs`). Fixture: `tests/fixtures/js_to_json/cases.json`. |
| `38a11b23d` | [utils] `fix_xml_ampersands`: Fix numeric character references (#17842) | Ported: matches one or more digits (`+` instead of `{0,4}`) for numeric character references (`src/extractor/f4m.rs`). |
| `72a28cf0e` | [utils] `unified_timestamp`: Fix AM/PM and timezone parsing (#17854) | Ported: updates timezone extraction (`Z` via `TIMEZONE_NAMES`, trailing whitespace strip), extracts `(?i)(?<=\d)\s*(AM|PM)\b` before timezone, applies `am_pm_delta` for 12 AM / 12 PM, and strips unrecognized trailing timezone tokens (`src/dates.rs`). Fixture: `tests/fixtures/dates/cases.json`. |
| `80f64ae73` | [ie/ebay:live] Add extractor (#15932) | Outside current scope: `EbayLiveIE` is a new extractor not yet ported (`EbayIE` itself was unchanged). |
| `5f19e76f4` | [ie] Calculate aspect ratio for DASH formats using SAR (#17868) | Ported: computes video `aspect_ratio` using `sar` when present (`src/dash.rs`), places `aspect_ratio` in `"dash"`/`"dash-direct"` format shapes (`src/info_order.rs`), and updates `tools/compare_dash.py`. Fixtures: `tests/fixtures/info_order/cases.json` and 55 DASH site fixtures. |
| `f78716ab9` | [rh:websockets] Fix connection context handling (#17793) | Python websockets request handler only. Not applicable. |
| `a93088192` | [rh:urllib] Preserve reasons in compressed responses (#17828) | Ported: preserves `hyper::ext::ReasonPhrase` when building decoded responses (`src/extractor/direct.rs`). |
| `c94b12cfc`, `971d8790d`, `6f132dc1c` | [rh:urllib] Internal urllib connection/EOF/file-response refactors (#17816, #17824, #17827) | Python `urllib` request handler internals only. Not applicable. |
| `a27c7d406` | [ie/facebook] Support browser impersonation (#18170) | Ported: adds `is_logged_in()`, requests `chrome-99` impersonation on tahoe POST (`require` when logged in, `attempt` otherwise), and moves logged-in `No video found` ahead of `is_age_gated` (`src/extractor/facebook.rs`). Fixture: `facebook`. |
| `f1e037e98` | [pp/ffmpeg] Avoid partial initialization of postprocessors (#18173) | Python postprocessor `__init__` cleanup only. Not applicable. |
| `74783ff0f`, `6ec0efa13`, `2cae166fe` | [rh:urllib] Remove `Authorization` (cross-origin) and `Proxy-Authorization` headers on redirect (#18175, #18178, #18179) | Ported: strips `Proxy-Authorization` unconditionally on redirect and strips `Authorization` on cross-origin redirects while allowing `http -> https` (`80 -> 443`) upgrades (`src/http/follow.rs`). Unit tests added. |
| `6bc92c036` | [utils] `smuggle_url`: Prevent input data mutation (#17851) | Ported: `smuggle()` merges existing smuggled data with new data taking precedence without mutating inputs (`src/extractor/brightcove.rs`). |
| `cf8ce41aa` | [ie/servus] Fix DASH formats extraction (#18190) | Ported: extracts `.mpd` DASH formats (`extract_mpd_fatal_id`), validates `url_or_none`, and raises `Unsupported video URL extension` via `raise_no_formats` (`src/extractor/servus.rs`). Fixture: `servus`. |
| `29fd6035d` | [ie/youtube] Add another `web_embedded` fallback (#18188) | Ported: detects `is_gated_community()` (`LOGIN_REQUIRED` with `"Please sign in"`) and appends `web_embedded` with warning (`src/extractor/youtube/watch.rs`). Fixture: `youtube-playability` (`GatedComm01`). |
| `7986d4ab8` | [ie/screenrec] Fix m3u8 formats extraction (#18132) | Ported: removes media-only `ext = m3u8` override so HLS formats stay `mp4` (`src/extractor/screenrec.rs`). Fixture: `screenrec`. |
| `185c7ac6e` | [ie/studyflix] Add extractor (#17867) | Outside current scope: new extractor `yt_dlp/extractor/studyflix.py` is unmapped and not ported. |
| `dd60cf8fa` | [ie/youtube:tab] Support show and course lockups (#18192) | Ported: handles `LOCKUP_CONTENT_TYPE_SHOW` and `LOCKUP_CONTENT_TYPE_COURSE` in `src/extractor/youtube/tab.rs`. Fixture: `youtube-tab-renderers`. |
| `d284ba027` | [ie/facebook] Fix description extraction when logged-in (#18130) | Ported: adds logged-in description fallback scanning `post` entries by attachment `media.id` (`src/extractor/facebook.rs`). Fixture: `facebook`. |
| `92976737e` | [ie/zdf:channel] Fix extraction for certain shows (#17963) | Ported: updates `COLLECTION_HASH` and `SEASON_HASH` (`src/extractor/zdf.rs`). Fixture: `zdf`. |
| `a09bdc57e` | [ie/MGTV] Support share URLs (#17224) | Ported: updates `_VALID_URL` to `[bsv]/(?:[^/?#]+/)*` (`src/extractor/mgtv.rs`). Fixture: `mgtv`. |
| `22d4842c0` | [ie/rutube] Surface error messages given by the site (#17579) | Ported: adds `no_404=true` in `download_api_options` (propagating to `RutubeEmbed`'s query) and surfaces `detail.type == "blocking_rule"` messages (`src/extractor/rutube.rs`). Fixture: `rutube`. |
| `01e25cf59` | [ie/youtube] Update ejs to 0.9.0 (#18193) | Ported: updates `vendor/ejs/yt.solver.core.js`, `vendor/ejs/yt.solver.lib.js`, `vendor/ejs/manifest.json`, `tools/test_ejs_assets.py`, and the stdin script envelope (`require`, `structuredClone`, `jsc.default(...)`) in `src/extractor/youtube/challenge.rs` and test helpers. |
| `129be0853`, `7912b5ffb`, `7d45d6287`, `2dac3f3f7`, `8a9aca706`, `78bf75243`, `4a30f99a1`, `1cc573c4f` | [ie/youtube] Player JS rework, default clients, webpage/`tv_simply` fixes, gated warnings, debug output, `player_js_variant`, livestream muxed m3u8 (#18135, #18187, #18196, #18199, #18202, #18223, #18247, #18251) | Ported in `src/extractor/youtube/{innertube,watch,streams}.rs` and `src/extractor/youtube.rs`: reverts 5-digit STS truncation, unconditional `player_response` skip, and `iframe_player_url` fallback; sets `DEFAULT_AUTHED_CLIENTS`/`DEFAULT_PREMIUM_CLIENTS` to `["tv_downgraded", "web"]`; adds `force_sts_suffix`/`discard_fetched_config` and `/tv` config download; expands variant tables split by STS suffix and `player_js_variant` override syntax; tracks per-client `player_url_map`; widens STS regex and adds `STS_CACHE`; adds livestream muxed m3u8 fallback (`android`/`mweb`) and `-CLIENT` exclusion; upgrades age-gate/sig/`n` warnings; dumps HTTP error bodies in `--write-pages`. Fixtures: `youtube-{args,auth,client-args,dumps,js,live,live-chat,live-from-start,playability,pot}`. |
| `8e2116f51` | Release 2026.12.06 | Superseded by `2026.12.12` (`86991dfea`). |
| `a5dca02d4` | [utils] `update_url_query`: Add `safe` parameter (#13362) | Not applicable: no callers in supported extractors pass `safe=`. |
| `fbd130eee` | [ie/patreon] Extract duration for more videos (#18201) | Outside current scope: `yt_dlp/extractor/patreon.py` is unmapped and not ported. |
| `55516e3b5` | [ie/canalalpha] Fix extractor (#17578) | Ported: rewrote `src/extractor/canalalpha.rs` to use `https://api.canalalpha.ch/v1/media/{video_id}`. Fixture: `canalalpha`. |
| `ab5a021e6` | [ie/nrl] Fix extractor (#15869) | Outside current scope: `yt_dlp/extractor/nrl.py` is unmapped and not ported. |
| `26a646abd` | [ie/spwn] Add extractor (#13536) | Outside current scope: new extractor `yt_dlp/extractor/spwn.py` is unmapped and not ported. |
| `9aefef95e`, `b8c5f6f87`, `65bef5dc8` | Format filtering of numeric string values and `_NUMERIC_FIELDS` (#18204, #18210, #18211) | Ported: adds `NUMERIC_FIELDS` (42 fields) and restricts numeric filter compilation to known numeric fields so string fields (`format_id`, `format_note`, `ext`, `language`, etc.) compare as strings (`src/format_select.rs`). Fixtures: `tests/fixtures/selectors/{upstream_selection,filters}.json`. |
| `0a59d9c4b` | [ie/xhamster] Fix extractor (#18213) | Ported: replaces `ByteGenerator` with algorithms `0..=5`, switches to custom-table base64 + keystream XOR deciphering, and drops `__needs_testing` (`src/extractor/xhamster.rs`). Fixture: `xhamster`. |
| `518fb6b14` | [update] Use `YTDLP_UPDATER_TOKEN` env var for GitHub auth (#18217) | Not applicable: `yt-dlp-rs` has no self-updater (`-U` stays an error). |
| `10200177a` | [fd/fragment] Apply downloader options to fragments (#18249) | Explicitly deferred: `src/fragment.rs` currently fetches each fragment in a single GET request and does not yet implement per-fragment `http_chunk_size` range-chunking (single-stream / DASH HTTP downloads via `HttpFD` and `indexed_fd` already apply `downloader_options.http_chunk_size`). |
| `1e7a39a4d`, `232f3b132` | [utils] `limit_length` fixes (#18248, #18253) | Not applicable: `limit_length` is not used by any supported component. |
| `20030aa2b` | [ie/urplay] Fix extractor (#18245) | Ported: rewrote `src/extractor/urplay.rs` to use `GeoContext::no_bypass(&["SE"])`, non-fatal webpage download, JSON-LD `VideoObject` extraction, and `media-api.urplay.se` with 403 Sweden geo-restriction check. Fixture: `urplay`. |
| `3a5a07662` | [ie/bilibili] Fix download errors (#18203) | Ported: adds `"downloader_options": {"http_chunk_size": 10 << 20}` to DASH, `durl`, multi-part FLV, and `BilibiliAudio` formats (`src/extractor/bilibili.rs`). Fixtures: `bilibili`, `bilibili-bangumi`, `bilibili-audio`. |
| `b4fb19878` | [ie/tv4] Support new URL format (#18254) | Ported: updates `_VALID_URL` for `(?:iframe/)?video/`, up to 2 path segments, and hex IDs (`src/extractor/tv4.rs`). Fixture: `tv4`. |
| `86991dfea` | Release 2026.12.12 | Version, changelog, and supported-sites list only. Updated `src/cache.rs` `UPSTREAM_VERSION`, `tests/cache.rs`, `tests/fixtures/sites/wikimedia/`, and regenerated `src/data/extractor_keys.tsv`, `src/extractor/url_literals.rs`, and `docs/SITES.md`. |

## Unmapped upstream files

- `yt_dlp/extractor/adn.py`, `yt_dlp/extractor/nrl.py`, `yt_dlp/extractor/patreon.py`,
  `yt_dlp/extractor/spwn.py`, `yt_dlp/extractor/studyflix.py`,
  `yt_dlp/extractor/trueid.py`, `yt_dlp/extractor/whowatch.py`: unported
  extractors; outside current scope.
- `yt_dlp/extractor/_extractors.py`: upstream extractor registration table
  (reflected via `tools/extractor_keys.py` and `tools/extractor_tiers.py`).
- `yt_dlp/compat/__init__.py`, `yt_dlp/compat/_deprecated.py`,
  `yt_dlp/utils/_deprecated.py`: Python deprecation shims; not applicable.
- `yt_dlp/update.py`: upstream self-updater (`-U` stays an explicit error in
  `yt-dlp-rs`); not applicable.
- `.github/workflows/**`, `CONTRIBUTING.md`, `CONTRIBUTORS`, `Changelog.md`,
  `Makefile`, `README.md`, `SECURITY.md`, `bundle/**`, `pyproject.toml`,
  `supportedsites.md`, `test/test_compat.py`, `test/test_networking_utils.py`,
  `test/test_socks.py`, `test/test_websockets.py`, `uv.lock`: upstream CI,
  packaging, Python-only tests, release metadata, and documentation only; not
  applicable.

## Verification

- Every saved site fixture (all 704 directories, 4,150+ cases) was verified
  against pinned upstream `86991dfea6bcfd83eb25c29579026f60460aed13` (`2026.12.12`).
- `capture_cli_contract.py`, `capture_info_order.py`, `capture_jsinterp.py`,
  `capture_js_to_json.py`, `capture_json_ld.py`, `compare_dates.py`,
  `compare_filters.py`, `compare_selectors.py`, `compare_selector_kinds.py`,
  `generate_adobepass_mso_info.py`, and `generate_peertube_instances.py` all
  matched pinned upstream `2026.12.12`.
- `tools/extractor_tiers.py --survey --upstream .upstream/yt-dlp` confirmed 909
  of 1,755 upstream listing entries, 0 broken-flag mismatches, 0 removed
  extractors still registered, exact `--list-extractors` order, and 0
  `--extractor-descriptions` differences.
- Vendored EJS assets (`vendor/ejs/yt.solver.{core,lib}.js`) were updated to
  `0.9.0` with exact SHA3-512 verification against upstream's `_info.py`; the
  saved `player-74edf1a3.js` challenge vectors (retained after upstream `5c5fdc15f`
  trimmed older players from `test_ejs_integration.py`) solve identically under
  EJS `0.9.0` with Deno (`2.9.9`).
- The global baseline, `PINNED_UPSTREAM`, generated tables
  (`src/data/extractor_keys.tsv`, `src/extractor/url_literals.rs`,
  `docs/SITES.md`), `vendor/ejs/manifest.json`, and fixture `upstream_commit`
  fields now name `86991dfea6bcfd83eb25c29579026f60460aed13`.
