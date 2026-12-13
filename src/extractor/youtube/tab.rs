//! Upstream `YoutubeTabIE` (`yt_dlp/extractor/youtube/_tab.py`): playlist
//! and channel tab pages as playlists of `url` entries, their metadata and
//! the browse API continuations.
use super::dict::parse_count;
use super::metadata::text as get_text;
use super::watch;
use crate::extractor::UrlRegex;
use crate::{Error, ExtractResult, PlaylistInfo, Result, VideoInfo};
use regex::Regex;
use reqwest::blocking::Client;
use serde_json::{Map, Value, json};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use url::Url;

pub(crate) const NAME: &str = "youtube:tab";
pub(crate) const KEY: &str = "YoutubeTab";

/// `'no-youtube-channel-redirect' in compat_opts`.
pub(crate) static NO_CHANNEL_REDIRECT: AtomicBool = AtomicBool::new(false);
/// `'no-youtube-unavailable-videos' in compat_opts`.
pub(crate) static NO_UNAVAILABLE_VIDEOS: AtomicBool = AtomicBool::new(false);
/// `self.get_param('playlist_items') == '0'`.
pub(crate) static PLAYLIST_ITEMS_ZERO: AtomicBool = AtomicBool::new(false);

fn compat(option: &AtomicBool) -> bool {
    option.load(Ordering::Relaxed)
}

/// `_configuration_arg(key, ie_key=YoutubeTabIE)`.
pub(super) fn tab_arg(key: &str) -> Vec<String> {
    crate::manifest_args::configuration_arg(KEY, key, false).unwrap_or_default()
}

/// `skip_webpage`: `youtubetab:skip=webpage`.
pub(super) fn skip_webpage() -> bool {
    tab_arg("skip").iter().any(|value| value == "webpage")
}

/// `self._parse_time_text(text, report_failure) if
/// self._configuration_arg('approximate_date', ie_key=YoutubeTabIE) else None`.
pub(super) fn approximate_timestamp(text: Option<&str>, report_failure: bool) -> Option<i64> {
    if tab_arg("approximate_date").is_empty() {
        return None;
    }
    super::dict::parse_time_text_reporting(text?, report_failure, NAME)
}

/// `_report_playlist_authcheck(ytcfg, fatal)`: without a webpage's
/// `ytcfg`, logged-in requests may miss private playlists.
pub(super) fn report_playlist_authcheck(
    ytcfg: &Map<String, Value>,
    fatal: bool,
    extractor: &str,
    temp_id: &str,
) -> Result<()> {
    if !ytcfg.is_empty() || !super::has_auth_cookies() {
        return Ok(());
    }
    const MESSAGE: &str = "Playlists that require authentication may not extract correctly without a successful webpage download";
    if fatal && !tab_arg("skip").iter().any(|value| value == "authcheck") {
        return Err(Error::Reported(format!(
            "[{extractor}] {temp_id}: {MESSAGE}. If you are not downloading private content, or your cookies are only for the first account and channel, pass \"--extractor-args youtubetab:skip=authcheck\" to skip this check"
        )));
    }
    crate::screen::warning_once(&format!("[{extractor}] {MESSAGE}"));
    Ok(())
}

const RESERVED_NAMES: &str = "channel|c|user|playlist|watch|w|v|embed|e|live|watch_popup|clip|shorts|movies|results|search|shared|hashtag|trending|explore|feed|feeds|browse|oembed|get_video_info|iframe_api|s/player|source|storefront|oops|index|account|t/terms|about|upload|signin|logout";

/// `_VALID_URL` and `_URL_RE`'s tail.
static URL_RE: LazyLock<UrlRegex> = LazyLock::new(|| {
    // The `(?!consent\.)` and direct-URL `(?!reserved\b)` look-aheads are
    // checked separately: the `regex` crate has no look-around.
    UrlRegex::new(format!(
        r"^(?P<pre>(?P<scheme>https?://)(?:\w+\.)?(?:youtube(?:kids)?\.com|{})/(?:(?P<channel_type>channel|c|user|browse)/|(?P<not_channel>feed/|hashtag/|(?:playlist|watch)\?.*?\blist=)|)(?P<id>[^/?#&]+))(?P<rest>.*)$",
        super::urls::invidious()
    ))
});
static RESERVED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^(?:{RESERVED_NAMES})\b")).unwrap());

struct UrlParts {
    pre: String,
    tab: String,
    post: String,
    id: String,
    not_channel: String,
    channel_type: Option<String>,
}

/// `_get_url_mobj`: `pre`, the channel `tab` and the `post` remainder.
fn url_parts(url: &str) -> Option<UrlParts> {
    let found = URL_RE.captures(url)?;
    if url[found["scheme"].len()..].starts_with("consent.") {
        return None;
    }
    let not_channel = found.name("not_channel").map_or("", |value| value.as_str());
    let channel_type = found.name("channel_type").map(|value| value.as_str());
    let id = &found["id"];
    // The direct URL form (`/@handle`, `/NAME`) must not be reserved.
    if channel_type.is_none()
        && not_channel.is_empty()
        && RESERVED.is_match(&url[found.name("id")?.start()..])
    {
        return None;
    }
    let rest = found.name("rest").map_or("", |value| value.as_str());
    let (tab, post) = if not_channel.is_empty() {
        // `(?(not_channel)|(?P<tab>/[^?#/]+))?`
        match rest.strip_prefix('/') {
            Some(after) => {
                let end = after.find(['?', '#', '/']).unwrap_or(after.len());
                if end == 0 {
                    (String::new(), rest.to_owned())
                } else {
                    (format!("/{}", &after[..end]), after[end..].to_owned())
                }
            }
            None => (String::new(), rest.to_owned()),
        }
    } else {
        (String::new(), rest.to_owned())
    };
    Some(UrlParts {
        pre: found["pre"].to_owned(),
        tab,
        post,
        id: id.to_owned(),
        not_channel: not_channel.to_owned(),
        channel_type: channel_type.map(str::to_owned),
    })
}

/// `YoutubeTabIE.suitable`: tab URLs that are not single videos.
pub fn suitable(url: &str) -> bool {
    url_parts(url).is_some() && !super::suitable(url)
}

/// Python truthiness of a JSON value.
pub(super) fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(items)) => !items.is_empty(),
        Some(Value::Object(object)) => !object.is_empty(),
    }
}

pub(super) fn at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut current = value;
    for key in path {
        current = match current {
            Value::Object(object) => object.get(*key)?,
            Value::Array(items) => items.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

pub(super) fn text_at(value: &Value, path: &[&str]) -> Option<String> {
    at(value, path).and_then(get_text)
}

/// `_get_count(data, path)`.
fn count_at(value: Option<&Value>) -> Option<i64> {
    let text = value.and_then(get_text).unwrap_or_default();
    if text.to_lowercase().starts_with("no ") {
        return Some(0);
    }
    parse_count(&text).or_else(|| {
        let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let digits: String = compact
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == ',')
            .filter(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    })
}

/// `^(UC[\w-]{22})$`.
pub(super) fn ucid_or_none(value: &str) -> Option<String> {
    let rest = value.strip_prefix("UC")?;
    (rest.chars().count() == 22
        && rest
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-'))
    .then(|| value.to_owned())
}

/// `ucid_from_url`.
fn ucid_from_url(url: &str) -> Option<String> {
    static UCID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:https?://(?:www\.)?youtube\.com)?/(UC[\w-]{22})").unwrap()
    });
    UCID.captures(url).map(|found| found[1].to_owned())
}

/// `handle_from_url`.
fn handle_from_url(url: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(url).decode_utf8_lossy();
    static HANDLE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:https?://(?:www\.)?youtube\.com)?/(@[\w.-]{3,30})").unwrap()
    });
    HANDLE.captures(&decoded).map(|found| found[1].to_owned())
}

/// `handle_or_none`.
fn handle_or_none(value: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(value).decode_utf8_lossy();
    static HANDLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(@[\w.-]{3,30})$").unwrap());
    HANDLE.captures(&decoded).map(|found| found[1].to_owned())
}

/// `_extract_thumbnails(data, path, final_key)`.
pub(super) fn thumbnails(data: Option<&Value>, final_key: &str) -> Vec<Value> {
    let mut found = Vec::new();
    for thumbnail in data
        .and_then(|data| data.get(final_key))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(url) = thumbnail
            .get("url")
            .and_then(Value::as_str)
            .and_then(super::super::json_ld::url_or_none)
        else {
            continue;
        };
        let url = if url.contains("maxresdefault") {
            url.split('?').next().unwrap_or(&url).to_owned()
        } else {
            url
        };
        let int = |key: &str| {
            thumbnail.get(key).and_then(|value| {
                value
                    .as_i64()
                    .or_else(|| value.as_str()?.trim().parse().ok())
            })
        };
        found.push(json!({"url": url, "height": int("height"), "width": int("width")}));
    }
    found
}

/// A `url_result(url, ie, video_id, video_title, **kwargs)` dict.
fn url_result(
    url: &str,
    ie: Option<&str>,
    id: Option<&str>,
    title: Option<String>,
    kwargs: Map<String, Value>,
) -> Map<String, Value> {
    let mut entry = kwargs;
    if let Some(ie) = ie {
        entry.insert("ie_key".into(), ie.into());
    }
    if let Some(id) = id {
        entry.insert("id".into(), id.into());
    }
    if let Some(title) = title {
        entry.insert("title".into(), title.into());
    }
    entry.insert("_type".into(), "url".into());
    entry.insert("url".into(), url.into());
    entry
}

/// `_availability` over optional flags.
fn availability(
    is_private: Option<bool>,
    needs_premium: Option<bool>,
    needs_subscription: Option<bool>,
    needs_auth: Option<bool>,
    is_unlisted: Option<bool>,
) -> Option<&'static str> {
    let all_known = [
        is_private,
        needs_premium,
        needs_subscription,
        needs_auth,
        is_unlisted,
    ]
    .iter()
    .all(Option::is_some);
    if is_private == Some(true) {
        Some("private")
    } else if needs_premium == Some(true) {
        Some("premium_only")
    } else if needs_subscription == Some(true) {
        Some("subscriber_only")
    } else if needs_auth == Some(true) {
        Some("needs_auth")
    } else if is_unlisted == Some(true) {
        Some("unlisted")
    } else if all_known {
        Some("public")
    } else {
        None
    }
}

/// `_extract_badges` for the badge kinds tabs use.
fn badge_kinds(list: Option<&Value>) -> Vec<&'static str> {
    let mut found = Vec::new();
    for item in list.and_then(Value::as_array).into_iter().flatten() {
        let Some(object) = item.as_object() else {
            continue;
        };
        for (key, badge) in object {
            if !key.to_lowercase().ends_with("badgerenderer") {
                continue;
            }
            let icon = at(badge, &["icon", "iconType"]).and_then(Value::as_str);
            let kind = match icon {
                Some("PRIVACY_UNLISTED") => Some("unlisted"),
                Some("PRIVACY_PRIVATE") => Some("private"),
                Some("PRIVACY_PUBLIC") => Some("public"),
                Some("CHECK_CIRCLE_THICK" | "OFFICIAL_ARTIST_BADGE" | "CHECK") => Some("verified"),
                _ => None,
            }
            .or(match badge.get("style").and_then(Value::as_str) {
                Some("BADGE_STYLE_TYPE_MEMBERS_ONLY") => Some("subscription"),
                Some("BADGE_STYLE_TYPE_PREMIUM") => Some("premium"),
                Some("BADGE_STYLE_TYPE_LIVE_NOW") => Some("live"),
                Some("BADGE_STYLE_TYPE_VERIFIED" | "BADGE_STYLE_TYPE_VERIFIED_ARTIST") => {
                    Some("verified")
                }
                _ => None,
            });
            if let Some(kind) = kind {
                found.push(kind);
                continue;
            }
            let label = [
                at(badge, &["label"]),
                at(badge, &["accessibilityData", "label"]),
                at(badge, &["tooltip"]),
                at(badge, &["iconTooltip"]),
            ]
            .into_iter()
            .flatten()
            .find_map(Value::as_str)
            .unwrap_or_default()
            .to_lowercase();
            for (needle, kind) in [
                ("unlisted", "unlisted"),
                ("private", "private"),
                ("members only", "subscription"),
                ("live", "live"),
                ("premium", "premium"),
                ("verified", "verified"),
                ("official artist channel", "verified"),
            ] {
                if label.contains(needle) {
                    found.push(kind);
                    break;
                }
            }
        }
    }
    found
}

/// `_extract_video`.
fn extract_video(renderer: &Value) -> Map<String, Value> {
    let video_id = renderer
        .get("videoId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let reel = at(
        renderer,
        &[
            "navigationEndpoint",
            "reelWatchEndpoint",
            "overlay",
            "reelPlayerOverlayRenderer",
            "reelPlayerHeaderSupportedRenderers",
            "reelPlayerHeaderRenderer",
        ],
    );
    let title = text_at(renderer, &["title"])
        .or_else(|| text_at(renderer, &["headline"]))
        .or_else(|| reel.and_then(|reel| text_at(reel, &["reelTitleText"])));
    let description = text_at(renderer, &["descriptionSnippet"]).or_else(|| {
        renderer
            .get("detailedMetadataSnippets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find_map(|snippet| text_at(snippet, &["snippetText"]))
    });
    let overlays: Vec<&Value> = renderer
        .get("thumbnailOverlays")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|overlay| overlay.get("thumbnailOverlayTimeStatusRenderer"))
        .collect();
    let mut duration = renderer.get("lengthSeconds").and_then(|value| {
        value
            .as_i64()
            .or_else(|| value.as_str()?.trim().parse().ok())
    });
    if duration.is_none() {
        let text = text_at(renderer, &["lengthText"]).or_else(|| {
            overlays
                .iter()
                .find_map(|overlay| text_at(overlay, &["text"]))
        });
        duration = text
            .and_then(|text| crate::parse_duration(&text))
            .map(|duration| duration.whole_seconds() as i64);
    }
    if duration.is_none() {
        static AGO: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)ago\s+(?P<duration>[a-z0-9 ,]+?)(?:\s+[\d,]+\s+views)?(?:\s+-\s+play\s+short)?$")
                .unwrap()
        });
        let label = at(
            renderer,
            &["title", "accessibility", "accessibilityData", "label"],
        )
        .and_then(Value::as_str)
        .unwrap_or_default();
        // `(ago)(?!.*\1)`: the last `ago`, any case (found in `label`
        // itself: lowercasing can change other characters' lengths).
        if let Some(position) = label
            .as_bytes()
            .windows(3)
            .rposition(|window| window.eq_ignore_ascii_case(b"ago"))
        {
            duration = AGO
                .captures(&label[position..])
                .and_then(|found| crate::parse_duration(&found["duration"]))
                .map(|duration| duration.whole_seconds() as i64);
        }
    }
    let byline_runs: Vec<&Value> = at(renderer, &["shortBylineText", "runs"])
        .and_then(Value::as_array)
        .map(|runs| runs.iter().collect())
        .unwrap_or_default();
    let channel_id = byline_runs
        .iter()
        .find_map(|run| {
            at(run, &["navigationEndpoint", "browseEndpoint", "browseId"]).and_then(Value::as_str)
        })
        .map(str::to_owned)
        .or_else(|| {
            reel.and_then(|reel| {
                at(
                    reel,
                    &["channelNavigationEndpoint", "browseEndpoint", "browseId"],
                )
                .and_then(Value::as_str)
                .map(str::to_owned)
            })
        })
        .and_then(|id| ucid_or_none(&id));
    let overlay_style = overlays
        .iter()
        .find_map(|overlay| overlay.get("style").and_then(Value::as_str));
    let badges = badge_kinds(renderer.get("badges"));
    let owner_badges = badge_kinds(renderer.get("ownerBadges"));
    let navigation_url = at(
        renderer,
        &[
            "navigationEndpoint",
            "commandMetadata",
            "webCommandMetadata",
            "url",
        ],
    )
    .and_then(Value::as_str)
    .and_then(|path| Url::parse("https://www.youtube.com/").ok()?.join(path).ok())
    .map(String::from)
    .unwrap_or_default();
    let url = if overlay_style == Some("SHORTS") || navigation_url.contains("/shorts/") {
        format!("https://www.youtube.com/shorts/{video_id}")
    } else {
        format!("https://www.youtube.com/watch?v={video_id}")
    };
    let time_text = text_at(renderer, &["publishedTimeText"])
        .or_else(|| text_at(renderer, &["videoInfo"]))
        .or_else(|| reel.and_then(|reel| text_at(reel, &["timestampText"])))
        .unwrap_or_default();
    let scheduled = at(renderer, &["upcomingEventData", "startTime"]).and_then(|value| {
        let text = match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        text.chars()
            .filter(|c| !matches!(c, ',' | '.' | '+'))
            .collect::<String>()
            .trim()
            .parse::<i64>()
            .ok()
    });
    let live_status = if scheduled.is_some() {
        Some("is_upcoming")
    } else if time_text.to_lowercase().contains("streamed") {
        Some("was_live")
    } else if overlay_style == Some("LIVE") || badges.contains(&"live") {
        Some("is_live")
    } else {
        None
    };
    let view_text = text_at(renderer, &["viewCountText"])
        .or_else(|| text_at(renderer, &["shortViewCountText"]))
        .or_else(|| text_at(renderer, &["videoInfo"]))
        .unwrap_or_default();
    let view_count = if view_text.to_lowercase().contains("no views") {
        Some(0)
    } else {
        count_at(Some(&json!({"simpleText": view_text})))
    };
    let view_field = if matches!(live_status, Some("is_live" | "is_upcoming")) {
        "concurrent_view_count"
    } else {
        "view_count"
    };
    let channel = text_at(renderer, &["ownerText"])
        .or_else(|| text_at(renderer, &["shortBylineText"]))
        .or_else(|| reel.and_then(|reel| text_at(reel, &["channelTitleText"])));
    let handle = byline_runs.iter().find_map(|run| {
        at(
            run,
            &[
                "navigationEndpoint",
                "commandMetadata",
                "webCommandMetadata",
                "url",
            ],
        )
        .or_else(|| {
            at(
                run,
                &["navigationEndpoint", "browseEndpoint", "canonicalBaseUrl"],
            )
        })
        .and_then(Value::as_str)
        .and_then(handle_from_url)
    });
    let mut entry = Map::new();
    entry.insert("_type".into(), "url".into());
    entry.insert("ie_key".into(), "Youtube".into());
    entry.insert("id".into(), video_id.into());
    entry.insert("url".into(), url.into());
    entry.insert("title".into(), title.into());
    entry.insert("description".into(), description.into());
    entry.insert("duration".into(), duration.into());
    entry.insert("channel_id".into(), channel_id.clone().into());
    entry.insert("channel".into(), channel.clone().into());
    entry.insert(
        "channel_url".into(),
        channel_id
            .map(|id| format!("https://www.youtube.com/channel/{id}"))
            .into(),
    );
    entry.insert("uploader".into(), channel.into());
    entry.insert("uploader_id".into(), handle.clone().into());
    entry.insert(
        "uploader_url".into(),
        handle
            .map(|handle| format!("https://www.youtube.com/{handle}"))
            .into(),
    );
    entry.insert(
        "thumbnails".into(),
        Value::Array(thumbnails(renderer.get("thumbnail"), "thumbnails")),
    );
    entry.insert(
        "timestamp".into(),
        approximate_timestamp(Some(&time_text), true).into(),
    );
    entry.insert("release_timestamp".into(), scheduled.into());
    entry.insert(
        "availability".into(),
        if badges.contains(&"public") {
            Some("public")
        } else {
            availability(
                badges.contains(&"private").then_some(true),
                badges.contains(&"premium").then_some(true),
                badges.contains(&"subscription").then_some(true),
                None,
                badges.contains(&"unlisted").then_some(true),
            )
        }
        .into(),
    );
    entry.insert(view_field.into(), view_count.into());
    entry.insert("live_status".into(), live_status.into());
    entry.insert(
        "channel_is_verified".into(),
        if owner_badges.contains(&"verified") {
            Value::Bool(true)
        } else {
            Value::Null
        },
    );
    entry
}

/// `_extract_channel_renderer`.
fn channel_renderer(renderer: &Value) -> Map<String, Value> {
    let channel_id = renderer
        .get("channelId")
        .and_then(Value::as_str)
        .and_then(ucid_or_none);
    let title = text_at(renderer, &["title"]);
    let channel_url = channel_id
        .as_ref()
        .map(|id| format!("https://www.youtube.com/channel/{id}"));
    let handle = at(
        renderer,
        &[
            "navigationEndpoint",
            "commandMetadata",
            "webCommandMetadata",
            "url",
        ],
    )
    .or_else(|| {
        at(
            renderer,
            &["navigationEndpoint", "browseEndpoint", "canonicalBaseUrl"],
        )
    })
    .and_then(Value::as_str)
    .and_then(handle_from_url)
    .or_else(|| text_at(renderer, &["subscriberCountText"]).and_then(|text| handle_or_none(&text)));
    let followers = count_at(renderer.get("subscriberCountText"))
        .or_else(|| count_at(renderer.get("videoCountText")));
    let mut entry = Map::new();
    entry.insert("_type".into(), "url".into());
    entry.insert("url".into(), channel_url.clone().into());
    entry.insert("id".into(), channel_id.clone().into());
    entry.insert("ie_key".into(), KEY.into());
    entry.insert("channel".into(), title.clone().into());
    entry.insert("uploader".into(), title.clone().into());
    entry.insert("channel_id".into(), channel_id.into());
    entry.insert("channel_url".into(), channel_url.into());
    entry.insert("title".into(), title.into());
    entry.insert("uploader_id".into(), handle.clone().into());
    entry.insert(
        "uploader_url".into(),
        handle
            .map(|handle| format!("https://www.youtube.com/{handle}"))
            .into(),
    );
    entry.insert("channel_follower_count".into(), followers.into());
    entry.insert(
        "thumbnails".into(),
        Value::Array(thumbnails(renderer.get("thumbnail"), "thumbnails")),
    );
    entry.insert(
        "playlist_count".into(),
        if count_at(renderer.get("subscriberCountText")).is_some() {
            count_at(renderer.get("videoCountText")).into()
        } else {
            Value::Null
        },
    );
    entry.insert(
        "description".into(),
        text_at(renderer, &["descriptionSnippet"]).into(),
    );
    entry.insert(
        "channel_is_verified".into(),
        if badge_kinds(renderer.get("ownerBadges")).contains(&"verified") {
            Value::Bool(true)
        } else {
            Value::Null
        },
    );
    entry
}

/// `_extract_lockup_view_model`.
fn lockup_view_model(model: &Value) -> Option<Map<String, Value>> {
    let content_id = model.get("contentId").and_then(Value::as_str)?;
    let (ie, url, thumbnail_path): (&str, String, &[&str]) =
        match model.get("contentType").and_then(Value::as_str) {
            Some("LOCKUP_CONTENT_TYPE_VIDEO") => (
                "Youtube",
                format!("https://www.youtube.com/watch?v={content_id}"),
                &["contentImage", "thumbnailViewModel", "image"],
            ),
            Some(
                "LOCKUP_CONTENT_TYPE_PLAYLIST"
                | "LOCKUP_CONTENT_TYPE_PODCAST"
                | "LOCKUP_CONTENT_TYPE_SHOW"
                | "LOCKUP_CONTENT_TYPE_COURSE",
            ) => (
                KEY,
                format!("https://www.youtube.com/playlist?list={content_id}"),
                &[
                    "contentImage",
                    "collectionThumbnailViewModel",
                    "primaryThumbnail",
                    "thumbnailViewModel",
                    "image",
                ],
            ),
            other => {
                crate::screen::warning_once(&format!(
                    "[youtube:tab] Unsupported lockup view model content type \"{}\"; {}",
                    other.unwrap_or("None"),
                    crate::BUG_REPORTS_MESSAGE
                ));
                return None;
            }
        };
    let lockup = at(model, &["metadata", "lockupMetadataViewModel"]);
    let content = lockup.and_then(|lockup| at(lockup, &["metadata", "contentMetadataViewModel"]));
    let badge_models: Vec<&Value> = at(model, &["contentImage", "thumbnailViewModel", "overlays"])
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .flat_map(|overlay| {
            [
                at(overlay, &["thumbnailBottomOverlayViewModel", "badges"]),
                at(
                    overlay,
                    &["thumbnailOverlayBadgeViewModel", "thumbnailBadges"],
                ),
            ]
        })
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|badge| {
            badge
                .get("thumbnailBadgeViewModel")
                .filter(|value| value.is_object())
        })
        .collect();
    let duration_text = badge_models
        .iter()
        .find_map(|badge| badge.get("text").and_then(Value::as_str))
        .map(str::to_lowercase);
    let badge_styles: Vec<&str> = badge_models
        .iter()
        .filter_map(|badge| badge.get("badgeStyle").and_then(Value::as_str))
        .collect();
    let rows: Vec<&Value> = content
        .and_then(|content| content.get("metadataRows"))
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default();
    let channel_part = rows
        .iter()
        .filter_map(|row| row.get("metadataParts").and_then(Value::as_array))
        .flatten()
        .find(|part| {
            truthy(at(
                part,
                &[
                    "text",
                    "commandRuns",
                    "0",
                    "onTap",
                    "innertubeCommand",
                    "browseEndpoint",
                    "browseId",
                ],
            ))
        })
        .and_then(|part| part.get("text"));
    let collaborators: Vec<&Value> = lockup
        .and_then(|lockup| {
            at(
                lockup,
                &[
                    "image",
                    "avatarStackViewModel",
                    "rendererContext",
                    "commandContext",
                    "onTap",
                    "innertubeCommand",
                    "showDialogCommand",
                    "panelLoadingStrategy",
                    "inlineContent",
                    "dialogViewModel",
                    "customContent",
                    "listViewModel",
                    "listItems",
                ],
            )
        })
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            at(item, &["listItemViewModel", "title"]).filter(|value| value.is_object())
        })
        .collect();
    let channel_source = channel_part.or_else(|| collaborators.first().copied());
    let mut channel_info = Map::new();
    if let Some(source) = channel_source {
        let browse = at(
            source,
            &[
                "commandRuns",
                "0",
                "onTap",
                "innertubeCommand",
                "browseEndpoint",
            ],
        );
        if let Some(name) = source.get("content").and_then(Value::as_str) {
            channel_info.insert("channel".into(), name.into());
        }
        if let Some(id) = browse
            .and_then(|browse| browse.get("browseId"))
            .and_then(Value::as_str)
            .and_then(ucid_or_none)
        {
            channel_info.insert("channel_id".into(), id.into());
        }
        if let Some(name) = source.get("content").and_then(Value::as_str) {
            channel_info.insert("uploader".into(), name.into());
        }
        if let Some(handle) = browse
            .and_then(|browse| browse.get("canonicalBaseUrl"))
            .and_then(Value::as_str)
            .and_then(handle_from_url)
        {
            channel_info.insert("uploader_id".into(), handle.into());
        }
    }
    let views_and_time: Vec<&Value> = rows
        .iter()
        .filter(|row| {
            row.get("metadataParts")
                .and_then(Value::as_array)
                .and_then(|parts| parts.last())
                .and_then(Value::as_object)
                .is_some_and(|part| part.contains_key("accessibilityLabel"))
        })
        .filter_map(|row| row.get("metadataParts").and_then(Value::as_array))
        .flatten()
        .collect();
    let relative = views_and_time
        .last()
        .and_then(|part| at(part, &["text", "content"]))
        .and_then(Value::as_str)
        .map(str::to_lowercase);
    let member_badges: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.get("badges").and_then(Value::as_array))
        .flatten()
        .filter_map(|badge| at(badge, &["badgeViewModel", "badgeStyle"]).and_then(Value::as_str))
        .collect();
    let mut kwargs = Map::new();
    kwargs.insert(
        "title".into(),
        lockup
            .and_then(|lockup| at(lockup, &["title", "content"]))
            .and_then(Value::as_str)
            .into(),
    );
    let mut image = model;
    for key in thumbnail_path {
        image = image.get(*key).unwrap_or(&Value::Null);
    }
    kwargs.insert(
        "thumbnails".into(),
        Value::Array(thumbnails(Some(image), "sources")),
    );
    kwargs.insert(
        "duration".into(),
        duration_text
            .as_deref()
            .and_then(crate::parse_duration)
            .map_or(Value::Null, |duration| match duration {
                crate::info::PyNumber::Int(value) => value.into(),
                crate::info::PyNumber::Float(value) => value.into(),
            }),
    );
    kwargs.insert(
        "view_count".into(),
        if views_and_time.len() == 2 {
            at(views_and_time[0], &["text", "content"])
                .and_then(Value::as_str)
                .and_then(parse_count)
                .into()
        } else {
            Value::Null
        },
    );
    kwargs.insert(
        "timestamp".into(),
        approximate_timestamp(relative.as_deref(), false).into(),
    );
    kwargs.insert(
        "live_status".into(),
        if duration_text.as_deref() == Some("upcoming") {
            Some("is_upcoming")
        } else if badge_styles.contains(&"THUMBNAIL_OVERLAY_BADGE_STYLE_LIVE") {
            Some("is_live")
        } else if relative
            .as_deref()
            .is_some_and(|text| text.contains("streamed"))
        {
            Some("was_live")
        } else {
            None
        }
        .into(),
    );
    kwargs.insert(
        "availability".into(),
        availability(
            None,
            None,
            Some(member_badges.contains(&"BADGE_MEMBERS_ONLY")),
            None,
            None,
        )
        .into(),
    );
    kwargs.insert(
        "channel_url".into(),
        channel_info
            .get("channel_id")
            .and_then(Value::as_str)
            .map(|id| format!("https://www.youtube.com/channel/{id}"))
            .into(),
    );
    kwargs.insert(
        "uploader_url".into(),
        channel_info
            .get("uploader_id")
            .and_then(Value::as_str)
            .map(|handle| format!("https://www.youtube.com/{handle}"))
            .into(),
    );
    let creators: Vec<Value> = collaborators
        .iter()
        .filter_map(|collaborator| collaborator.get("content").and_then(Value::as_str))
        .map(Value::from)
        .collect();
    kwargs.insert(
        "creators".into(),
        if creators.is_empty() {
            Value::Null
        } else {
            Value::Array(creators)
        },
    );
    kwargs.extend(channel_info);
    Some(url_result(&url, Some(ie), Some(content_id), None, kwargs))
}

/// `_extract_basic_item_renderer`.
fn basic_item_renderer(item: &Value) -> Option<&Value> {
    for (key, renderer) in item.as_object()? {
        if !renderer.is_object() {
            continue;
        }
        if matches!(
            key.as_str(),
            "playlistRenderer"
                | "videoRenderer"
                | "channelRenderer"
                | "showRenderer"
                | "reelItemRenderer"
        ) || (key.starts_with("grid") && key.ends_with("Renderer"))
        {
            return Some(renderer);
        }
    }
    None
}

/// `_grid_entries`.
fn grid_entries(grid: &Value, entries: &mut Vec<Map<String, Value>>) {
    for item in grid
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !item.is_object() {
            continue;
        }
        if let Some(model) = item
            .get("lockupViewModel")
            .filter(|value| value.is_object())
        {
            entries.extend(lockup_view_model(model));
            continue;
        }
        let Some(renderer) = basic_item_renderer(item) else {
            continue;
        };
        let title = text_at(renderer, &["title"]);
        if let Some(playlist_id) = renderer
            .get("playlistId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        {
            entries.push(url_result(
                &format!("https://www.youtube.com/playlist?list={playlist_id}"),
                Some(KEY),
                Some(playlist_id),
                title,
                Map::new(),
            ));
            continue;
        }
        if truthy(renderer.get("videoId")) {
            entries.push(extract_video(renderer));
            continue;
        }
        if truthy(renderer.get("channelId")) {
            entries.push(channel_renderer(renderer));
            continue;
        }
        if let Some(endpoint) = at(
            renderer,
            &[
                "navigationEndpoint",
                "commandMetadata",
                "webCommandMetadata",
                "url",
            ],
        )
        .and_then(Value::as_str)
        .and_then(|path| Url::parse("https://www.youtube.com/").ok()?.join(path).ok())
        {
            let endpoint = endpoint.to_string();
            let (ie, id) = if suitable(&endpoint) {
                (KEY, url_parts(&endpoint).map(|parts| parts.id))
            } else if super::suitable(&endpoint) {
                ("Youtube", super::temp_id(&endpoint))
            } else {
                continue;
            };
            entries.push(url_result(
                &endpoint,
                Some(ie),
                id.as_deref(),
                title,
                Map::new(),
            ));
        }
    }
}

/// `_playlist_entries`.
fn playlist_entries(list: &Value, entries: &mut Vec<Map<String, Value>>) {
    for content in list
        .get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(renderer) = content
            .get("playlistVideoRenderer")
            .or_else(|| content.get("playlistPanelVideoRenderer"))
            .filter(|value| value.is_object())
        else {
            continue;
        };
        if !truthy(renderer.get("videoId")) {
            continue;
        }
        entries.push(extract_video(renderer));
    }
}

/// `_rich_entries`.
fn rich_entries(item: &Value, entries: &mut Vec<Map<String, Value>>) {
    if let Some(model) = at(item, &["content", "lockupViewModel"]).filter(|value| value.is_object())
    {
        entries.extend(lockup_view_model(model));
        return;
    }
    let renderer = [
        "videoRenderer",
        "reelItemRenderer",
        "playlistRenderer",
        "shortsLockupViewModel",
    ]
    .iter()
    .find_map(|key| at(item, &["content", key]))
    .unwrap_or(&Value::Null);
    if truthy(renderer.get("videoId")) {
        entries.push(extract_video(renderer));
        return;
    }
    if let Some(playlist_id) = renderer
        .get("playlistId")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        entries.push(url_result(
            &format!("https://www.youtube.com/playlist?list={playlist_id}"),
            Some(KEY),
            Some(playlist_id),
            text_at(renderer, &["title"]),
            Map::new(),
        ));
        return;
    }
    if truthy(renderer.get("entityId")) {
        let Some(video_id) = at(
            renderer,
            &["onTap", "innertubeCommand", "reelWatchEndpoint", "videoId"],
        )
        .and_then(Value::as_str) else {
            return;
        };
        static SHORT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^(.+), (?:[\d,.]+(?:[KM]| million)?|No) views? - play Short$").unwrap()
        });
        let title = at(renderer, &["overlayMetadata", "primaryText", "content"])
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| {
                renderer
                    .get("accessibilityText")
                    .and_then(Value::as_str)
                    .and_then(|text| SHORT.captures(text))
                    .map(|found| found[1].to_owned())
            });
        let mut kwargs = Map::new();
        if let Some(title) = title {
            kwargs.insert("title".into(), title.into());
        }
        if let Some(views) = at(renderer, &["overlayMetadata", "secondaryText", "content"])
            .and_then(Value::as_str)
            .and_then(parse_count)
        {
            kwargs.insert("view_count".into(), views.into());
        }
        kwargs.insert(
            "thumbnails".into(),
            Value::Array(thumbnails(
                at(
                    renderer,
                    &["thumbnailViewModel", "thumbnailViewModel", "image"],
                ),
                "sources",
            )),
        );
        entries.push(url_result(
            &format!("https://www.youtube.com/shorts/{video_id}"),
            Some("Youtube"),
            Some(video_id),
            None,
            kwargs,
        ));
    }
}

/// `urljoin(base, path)` for a string path (`None` otherwise).
fn join_url(base: &str, path: Option<&Value>) -> Option<String> {
    let path = path?.as_str().filter(|path| !path.is_empty())?;
    Some(Url::parse(base).ok()?.join(path).ok()?.to_string())
}

/// `_shelf_entries_from_content`: a shelf's grid or expanded contents
/// (upstream ignores `horizontalListRenderer`).
fn shelf_entries_from_content(shelf: &Value, entries: &mut Vec<Map<String, Value>>) {
    let Some(content) = shelf.get("content").filter(|value| value.is_object()) else {
        return;
    };
    if let Some(renderer) = ["gridRenderer", "expandedShelfContentsRenderer"]
        .iter()
        .find_map(|key| content.get(*key).filter(|value| truthy(Some(value))))
    {
        grid_entries(renderer, entries);
    }
}

/// `_shelf_entries(shelf_renderer)`: the shelf's own URL (without an
/// extractor), then its content's entries.
fn shelf_entries(shelf: &Value, entries: &mut Vec<Map<String, Value>>) {
    let endpoint = at(
        shelf,
        &["endpoint", "commandMetadata", "webCommandMetadata", "url"],
    );
    if let Some(shelf_url) = join_url("https://www.youtube.com", endpoint) {
        entries.push(url_result(
            &shelf_url,
            None,
            None,
            text_at(shelf, &["title"]),
            Map::new(),
        ));
    }
    shelf_entries_from_content(shelf, entries);
}

/// `_music_reponsive_list_entry`.
fn music_responsive_list_entry(renderer: &Value) -> Option<Map<String, Value>> {
    let string = |path: &[&str]| at(renderer, path).and_then(Value::as_str);
    if let Some(video_id) = string(&["playlistItemData", "videoId"]) {
        let title = at(
            renderer,
            &[
                "flexColumns",
                "0",
                "musicResponsiveListItemFlexColumnRenderer",
                "text",
                "runs",
                "0",
                "text",
            ],
        )
        .cloned()
        .unwrap_or(Value::Null);
        let mut kwargs = Map::new();
        kwargs.insert("title".into(), title);
        return Some(url_result(
            &format!("https://music.youtube.com/watch?v={video_id}"),
            Some("Youtube"),
            Some(video_id),
            None,
            kwargs,
        ));
    }
    if let Some(playlist_id) = string(&["navigationEndpoint", "watchEndpoint", "playlistId"]) {
        let url = match string(&["navigationEndpoint", "watchEndpoint", "videoId"]) {
            Some(video_id) => {
                format!("https://music.youtube.com/watch?v={video_id}&list={playlist_id}")
            }
            None => format!("https://music.youtube.com/playlist?list={playlist_id}"),
        };
        return Some(url_result(
            &url,
            Some(KEY),
            Some(playlist_id),
            None,
            Map::new(),
        ));
    }
    let browse_id = string(&["navigationEndpoint", "browseEndpoint", "browseId"])?;
    Some(url_result(
        &format!("https://music.youtube.com/browse/{browse_id}"),
        Some(KEY),
        Some(browse_id),
        None,
        Map::new(),
    ))
}

/// `_hashtag_tile_entry`.
fn hashtag_tile_entry(renderer: &Value) -> Option<Map<String, Value>> {
    let url = join_url(
        "https://youtube.com",
        at(
            renderer,
            &[
                "onTapCommand",
                "commandMetadata",
                "webCommandMetadata",
                "url",
            ],
        ),
    )?;
    let mut kwargs = Map::new();
    kwargs.insert("title".into(), text_at(renderer, &["hashtag"]).into());
    Some(url_result(&url, Some(KEY), None, None, kwargs))
}

/// `_post_thread_entries`: a community post's attached video and playlist,
/// then the videos its text links to.
fn post_thread_entries(thread: &Value, entries: &mut Vec<Map<String, Value>>) {
    let Some(post) =
        at(thread, &["post", "backstagePostRenderer"]).filter(|value| value.is_object())
    else {
        return;
    };
    let video_id = at(post, &["backstageAttachment", "videoRenderer"])
        .filter(|value| value.is_object())
        .and_then(|video| {
            let id = video.get("videoId").filter(|id| truthy(Some(id)))?;
            entries.push(extract_video(video));
            Some(id.clone())
        });
    if let Some(playlist_id) = at(
        post,
        &["backstageAttachment", "playlistRenderer", "playlistId"],
    )
    .and_then(Value::as_str)
    .filter(|id| !id.is_empty())
    {
        entries.push(url_result(
            &format!("https://www.youtube.com/playlist?list={playlist_id}"),
            Some(KEY),
            Some(playlist_id),
            None,
            Map::new(),
        ));
    }
    for run in at(post, &["contentText", "runs"])
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(url) = at(run, &["navigationEndpoint", "urlEndpoint", "url"])
            .and_then(Value::as_str)
            .filter(|url| !url.is_empty())
        else {
            continue;
        };
        if !super::suitable(url) {
            continue;
        }
        let linked = super::temp_id(url);
        if linked.is_some() && linked.as_deref() == video_id.as_ref().and_then(Value::as_str) {
            continue;
        }
        entries.push(url_result(
            url,
            Some("Youtube"),
            linked.as_deref(),
            None,
            Map::new(),
        ));
    }
}

/// `_post_thread_continuation_entries`.
fn post_thread_continuation_entries(parent: &Value, entries: &mut Vec<Map<String, Value>>) {
    for content in parent
        .get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(thread) = content
            .get("backstagePostThreadRenderer")
            .filter(|value| value.is_object())
        {
            post_thread_entries(thread, entries);
        } else if let Some(video) = content
            .get("videoRenderer")
            .filter(|value| value.is_object())
            && truthy(video.get("videoId"))
        {
            entries.push(extract_video(video));
        }
    }
}

/// `_report_history_entries`: the videos linked from report history rows.
fn report_history_entries(table: &Value, entries: &mut Vec<Map<String, Value>>) {
    let each = |value: Option<&Value>| -> Vec<Value> {
        value.and_then(Value::as_array).cloned().unwrap_or_default()
    };
    for row in each(table.get("rows")) {
        for cell in each(at(&row, &["reportHistoryTableRowRenderer", "cells"])) {
            let runs = at(
                &cell,
                &[
                    "reportHistoryTableCellRenderer",
                    "cell",
                    "reportHistoryTableTextCellRenderer",
                    "text",
                    "runs",
                ],
            );
            for run in each(runs) {
                let path = at(
                    &run,
                    &[
                        "navigationEndpoint",
                        "commandMetadata",
                        "webCommandMetadata",
                        "url",
                    ],
                );
                if let Some(url) = join_url("https://www.youtube.com", path) {
                    entries.push(url_result(&url, Some("Youtube"), None, None, Map::new()));
                }
            }
        }
    }
}

/// `_build_api_continuation_query`.
pub(super) fn continuation_query(token: &str, ctp: Option<&str>) -> Map<String, Value> {
    let mut query = Map::new();
    query.insert("continuation".into(), token.into());
    if let Some(ctp) = ctp.filter(|ctp| !ctp.is_empty()) {
        query.insert("clickTracking".into(), json!({"clickTrackingParams": ctp}));
    }
    query
}

/// `_extract_continuation`.
pub(super) fn extract_continuation(renderer: &Value) -> Option<Map<String, Value>> {
    let next = at(renderer, &["continuations", "0", "nextContinuationData"])
        .or_else(|| at(renderer, &["continuation", "reloadContinuationData"]))
        .filter(|value| value.is_object());
    if let Some(next) = next {
        let token = next.get("continuation").and_then(Value::as_str)?;
        return Some(continuation_query(
            token,
            next.get("clickTrackingParams").and_then(Value::as_str),
        ));
    }
    for key in ["contents", "items", "rows", "subThreads"] {
        for item in renderer
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let endpoints = [
                at(item, &["continuationItemRenderer", "continuationEndpoint"]),
                at(
                    item,
                    &[
                        "continuationItemRenderer",
                        "button",
                        "buttonRenderer",
                        "command",
                    ],
                ),
                at(
                    item,
                    &[
                        "continuationItemViewModel",
                        "continuationCommand",
                        "innertubeCommand",
                    ],
                ),
            ];
            for endpoint in endpoints.into_iter().flatten() {
                let mut commands: Vec<&Value> =
                    at(endpoint, &["commandExecutorCommand", "commands"])
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter(|command| command.is_object())
                        .collect();
                commands.push(endpoint);
                for command in commands {
                    if let Some(token) =
                        at(command, &["continuationCommand", "token"]).and_then(Value::as_str)
                    {
                        return Some(continuation_query(
                            token,
                            command.get("clickTrackingParams").and_then(Value::as_str),
                        ));
                    }
                }
            }
        }
    }
    None
}

/// `_extract_entries`: the entries of a section list or rich grid and its
/// continuation.
pub(super) fn extract_entries(
    parent: &Value,
    entries: &mut Vec<Map<String, Value>>,
) -> Option<Map<String, Value>> {
    let mut continuation: Option<Map<String, Value>> = None;
    for content in parent
        .get("contents")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if !content.is_object() {
            continue;
        }
        let section = [
            "itemSectionRenderer",
            "musicShelfRenderer",
            "musicShelfContinuation",
        ]
        .iter()
        .find_map(|key| content.get(*key).filter(|value| value.is_object()));
        let Some(section) = section else {
            if let Some(item) = content
                .get("richItemRenderer")
                .filter(|value| truthy(Some(value)))
            {
                rich_entries(item, entries);
                continuation = extract_continuation(parent);
            } else if truthy(content.get("reportHistorySectionRenderer")) {
                // https://www.youtube.com/reporthistory
                let table = at(
                    content,
                    &["reportHistorySectionRenderer", "table", "tableRenderer"],
                )
                .unwrap_or(&Value::Null);
                report_history_entries(table, entries);
                continuation = extract_continuation(table);
            }
            continue;
        };
        for item in section
            .get("contents")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(object) = item.as_object() else {
                continue;
            };
            for (key, renderer) in object {
                let known = match key.as_str() {
                    "playlistVideoListRenderer" => {
                        playlist_entries(renderer, entries);
                        true
                    }
                    "gridRenderer" | "reelShelfRenderer" => {
                        grid_entries(renderer, entries);
                        true
                    }
                    "videoRenderer" => {
                        if truthy(renderer.get("videoId")) {
                            entries.push(extract_video(renderer));
                        }
                        true
                    }
                    "playlistRenderer" => {
                        grid_entries(&json!({"items": [{"playlistRenderer": renderer}]}), entries);
                        true
                    }
                    "channelRenderer" => {
                        grid_entries(&json!({"items": [{"channelRenderer": renderer}]}), entries);
                        true
                    }
                    "richGridRenderer" => {
                        continuation = extract_entries(renderer, entries);
                        true
                    }
                    "lockupViewModel" => {
                        entries.extend(lockup_view_model(renderer));
                        true
                    }
                    "shelfRenderer" => {
                        shelf_entries(renderer, entries);
                        true
                    }
                    "musicResponsiveListItemRenderer" => {
                        entries.extend(music_responsive_list_entry(renderer));
                        true
                    }
                    "backstagePostThreadRenderer" => {
                        post_thread_entries(renderer, entries);
                        true
                    }
                    "hashtagTileRenderer" => {
                        entries.extend(hashtag_tile_entry(renderer));
                        true
                    }
                    _ => false,
                };
                if known {
                    if key != "richGridRenderer" {
                        continuation = extract_continuation(renderer);
                    }
                    break;
                }
            }
        }
        if continuation.is_none() {
            continuation = extract_continuation(section);
        }
    }
    if continuation.is_none() {
        continuation = extract_continuation(parent);
    }
    continuation
}

/// A browse API request (`_extract_response(ep='browse')`).
pub(super) fn browse(
    client: &Client,
    item_id: &str,
    ytcfg: &Map<String, Value>,
    visitor: Option<&str>,
    query: Map<String, Value>,
    note: &str,
) -> Result<Value> {
    watch::innertube_api(client, "browse", NAME, item_id, ytcfg, visitor, query, note)
}

/// `_entries`: the selected tab's first page of entries, and the state for
/// [`fetch_pages`] (upstream's generator fetches the following pages as the
/// playlist is processed, and is only exhausted once read past its end).
fn tab_entries(
    tab: &Value,
    item_id: &str,
    ytcfg: &Map<String, Value>,
    visitor: Option<String>,
) -> (Vec<Map<String, Value>>, Option<Value>) {
    let mut entries = Vec::new();
    let Some(content) = tab.get("content").filter(|value| value.is_object()) else {
        return (entries, None);
    };
    let parent = content
        .get("sectionListRenderer")
        .or_else(|| content.get("richGridRenderer"))
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    let query = extract_entries(&parent, &mut entries);
    let state = json!({
        "item_id": item_id,
        "ytcfg": ytcfg,
        "visitor": visitor,
        "query": query,
        "seen": [],
        "page": 1,
    });
    (entries, Some(state))
}

/// `_entries`' continuation pages from `state` until `limit` entries (or
/// the end): the remaining state unless the entries were read past their end.
pub(crate) fn fetch_pages(
    client: &Client,
    state: Value,
    limit: Option<usize>,
    out: &mut Vec<VideoInfo>,
) -> Result<Option<Value>> {
    if state["kind"] == "notifications" {
        return super::notifications::fetch_pages(client, state, limit, out);
    }
    if state["kind"] == "search" {
        return super::search::fetch_pages(client, state, limit, out);
    }
    if state["kind"] == "inline" {
        return fetch_inline_pages(client, state, limit, out);
    }
    let item_id = state["item_id"].as_str().unwrap_or_default().to_owned();
    let music = state["music"] == true;
    let ytcfg = state["ytcfg"].as_object().cloned().unwrap_or_default();
    let mut visitor = state["visitor"].as_str().map(str::to_owned);
    let mut seen: std::collections::HashSet<String> = state["seen"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|token| token.as_str().map(str::to_owned))
        .collect();
    let mut page = state["page"].as_u64().unwrap_or(1);
    let mut continuation = state["query"].as_object().cloned();
    let remaining = |query: Option<Map<String, Value>>,
                     seen: std::collections::HashSet<String>,
                     visitor: Option<String>,
                     page: u64| {
        json!({
            "item_id": item_id,
            "ytcfg": ytcfg,
            "visitor": visitor,
            "query": query,
            "seen": seen.into_iter().collect::<Vec<_>>(),
            "page": page,
            "music": music,
        })
    };
    let satisfied = |out: &Vec<VideoInfo>| limit.is_some_and(|limit| out.len() >= limit);
    if continuation.is_none() && satisfied(out) {
        return Ok(Some(remaining(None, seen, visitor, page)));
    }
    while let Some(query) = continuation.take() {
        if satisfied(out) {
            return Ok(Some(remaining(Some(query), seen, visitor, page)));
        }
        let mut entries = Vec::new();
        let token = query
            .get("continuation")
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(token) = &token
            && !seen.insert(token.clone())
        {
            crate::screen::extractor_debug("Detected YouTube feed looping - assuming end of feed.");
            break;
        }
        let response = browse(
            client,
            &format!("{item_id} page {page}"),
            &ytcfg,
            visitor.as_deref(),
            query,
            "Downloading API JSON",
        )?;
        page += 1;
        if let Some(found) = watch::visitor_from(&response) {
            visitor = Some(found);
        }
        let items = ["onResponseReceivedActions", "onResponseReceivedEndpoints"]
            .iter()
            .filter_map(|key| response.get(*key).and_then(Value::as_array))
            .flatten()
            .find_map(|action| {
                at(
                    action,
                    &["appendContinuationItemsAction", "continuationItems"],
                )
            })
            .or_else(|| response.get("continuationContents"))
            .cloned()
            .unwrap_or(Value::Null);
        let first = items
            .as_array()
            .and_then(|items| items.first())
            .or(Some(&items))
            .filter(|value| value.is_object())
            .cloned()
            .unwrap_or_else(|| json!({}));
        let mut renderer_found = false;
        for key in first
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, _)| key.clone())
        {
            let parent_key = match key.as_str() {
                "videoRenderer"
                | "gridPlaylistRenderer"
                | "gridVideoRenderer"
                | "gridChannelRenderer"
                | "lockupViewModel" => Some("items"),
                "playlistVideoRenderer"
                | "itemSectionRenderer"
                | "richItemRenderer"
                | "backstagePostThreadRenderer" => Some("contents"),
                "reportHistoryTableRowRenderer" => Some("rows"),
                "playlistVideoListContinuation"
                | "gridContinuation"
                | "itemSectionContinuation"
                | "sectionListContinuation" => None,
                _ => continue,
            };
            let wrapped = match parent_key {
                Some(parent_key) => json!({parent_key: items.clone()}),
                None => items.clone(),
            };
            renderer_found = true;
            let found = match key.as_str() {
                "playlistVideoRenderer" | "playlistVideoListContinuation" => {
                    playlist_entries(&wrapped, &mut entries);
                    None
                }
                "itemSectionRenderer" | "richItemRenderer" | "sectionListContinuation" => {
                    extract_entries(&wrapped, &mut entries)
                }
                "backstagePostThreadRenderer" | "itemSectionContinuation" => {
                    post_thread_continuation_entries(&wrapped, &mut entries);
                    None
                }
                "reportHistoryTableRowRenderer" => {
                    report_history_entries(&wrapped, &mut entries);
                    None
                }
                _ => {
                    grid_entries(&wrapped, &mut entries);
                    None
                }
            };
            continuation = found.or_else(|| extract_continuation(&wrapped));
        }
        if continuation.is_none() {
            continuation = extract_continuation(&json!({"contents": [first]}));
        }
        for entry in entries {
            let mut entry = entry_info(entry)?;
            if music {
                music_entry(&mut entry);
            }
            out.push(entry);
        }
        if continuation.is_none() && !renderer_found {
            break;
        }
    }
    // The last page's entries were enough: the end was not read past.
    if satisfied(out) {
        return Ok(Some(remaining(None, seen, visitor, page)));
    }
    Ok(None)
}

/// `_extract_tab_renderers`.
fn tab_renderers(data: &Value) -> Vec<&Value> {
    at(
        data,
        &["contents", "twoColumnBrowseResultsRenderer", "tabs"],
    )
    .and_then(Value::as_array)
    .into_iter()
    .flatten()
    .filter_map(|tab| {
        tab.get("tabRenderer")
            .or_else(|| tab.get("expandableTabRenderer"))
            .filter(|value| value.is_object())
    })
    .collect()
}

/// `_extract_sidebar_info_renderer`.
fn sidebar_renderer<'a>(data: &'a Value, name: &str) -> Option<&'a Value> {
    at(data, &["sidebar", "playlistSidebarRenderer", "items"])
        .and_then(Value::as_array)?
        .iter()
        .find_map(|item| item.get(name).filter(|value| truthy(Some(value))))
}

/// `_extract_availability`.
fn tab_availability(data: &Value) -> Option<&'static str> {
    let sidebar = sidebar_renderer(data, "playlistSidebarPrimaryInfoRenderer");
    let header = at(data, &["header", "playlistHeaderRenderer"]);
    let privacy = header
        .and_then(|header| header.get("privacy"))
        .and_then(Value::as_str);
    let badges = badge_kinds(sidebar.and_then(|sidebar| sidebar.get("badges")));
    let icon = [header, sidebar].into_iter().flatten().find_map(|source| {
        at(
            source,
            &[
                "privacyForm",
                "dropdownFormFieldRenderer",
                "dropdown",
                "dropdownRenderer",
                "entries",
            ],
        )?
        .as_array()?
        .iter()
        .find(|entry| {
            at(entry, &["privacyDropdownItemRenderer", "isSelected"]) == Some(&Value::Bool(true))
        })
        .and_then(|entry| at(entry, &["privacyDropdownItemRenderer", "icon", "iconType"]))
        .and_then(Value::as_str)
    });
    let micro = at(data, &["microformat", "microformatDataRenderer"]);
    let is_private = if let Some(privacy) = privacy {
        Some(badges.contains(&"private") || privacy == "PRIVATE")
    } else {
        icon.map(|icon| icon == "PRIVACY_PRIVATE")
    };
    let is_unlisted = if let Some(privacy) = privacy {
        Some(badges.contains(&"unlisted") || privacy == "UNLISTED")
    } else if let Some(icon) = icon {
        Some(icon == "PRIVACY_UNLISTED")
    } else {
        micro
            .and_then(|micro| micro.get("unlisted"))
            .and_then(Value::as_bool)
    };
    if let Some(value) = availability(
        is_private,
        badges.contains(&"premium").then_some(true),
        badges.contains(&"subscription").then_some(true),
        Some(false),
        is_unlisted,
    ) {
        return Some(value);
    }
    if badges.contains(&"public")
        || privacy == Some("PUBLIC")
        || icon == Some("PRIVACY_PUBLIC")
        || micro
            .and_then(|micro| micro.get("noindex"))
            .and_then(Value::as_bool)
            == Some(false)
    {
        return Some("public");
    }
    None
}

/// `_extract_metadata_from_tabs`.
fn tab_metadata(item_id: &str, data: &Value) -> Map<String, Value> {
    let mut info = Map::new();
    info.insert("id".into(), item_id.into());
    let channel_metadata =
        at(data, &["metadata", "channelMetadataRenderer"]).filter(|value| value.is_object());
    let metadata = if let Some(renderer) = channel_metadata {
        let channel_id = renderer
            .get("externalId")
            .and_then(Value::as_str)
            .and_then(ucid_or_none)
            .or_else(|| {
                renderer
                    .get("channelUrl")
                    .and_then(Value::as_str)
                    .and_then(ucid_from_url)
            });
        info.insert(
            "channel".into(),
            renderer.get("title").cloned().unwrap_or(Value::Null),
        );
        info.insert("channel_id".into(), channel_id.clone().into());
        if let Some(channel_id) = channel_id {
            info.insert("id".into(), channel_id.into());
        }
        Some(renderer)
    } else {
        at(data, &["metadata", "playlistMetadataRenderer"]).filter(|value| value.is_object())
    };
    let page_header = at(
        data,
        &[
            "header",
            "pageHeaderRenderer",
            "content",
            "pageHeaderViewModel",
        ],
    )
    .filter(|value| value.is_object());
    let uncropped = |url: &str| {
        super::super::json_ld::url_or_none(&format!("{}=s0", url.split('=').next().unwrap_or(url)))
    };
    let mut avatar = thumbnails(
        metadata.and_then(|metadata| metadata.get("avatar")),
        "thumbnails",
    );
    if let Some(first) = avatar
        .first()
        .and_then(|thumbnail| thumbnail.get("url"))
        .and_then(Value::as_str)
        .and_then(uncropped)
    {
        avatar.push(json!({"url": first, "id": "avatar_uncropped", "preference": 1}));
    }
    let mut banners: Vec<Value> = data
        .get("header")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .flat_map(|(_, header)| {
            ["banner", "mobileBanner", "tvBanner"]
                .into_iter()
                .flat_map(|key| thumbnails(header.get(key), "thumbnails"))
                .collect::<Vec<_>>()
        })
        .collect();
    if banners.is_empty() {
        banners = thumbnails(
            page_header.and_then(|header| at(header, &["banner", "imageBannerViewModel", "image"])),
            "sources",
        );
    }
    for banner in &mut banners {
        if let Some(object) = banner.as_object_mut() {
            object.insert("preference".into(), (-10).into());
        }
    }
    if let Some(first) = banners
        .first()
        .and_then(|thumbnail| thumbnail.get("url"))
        .and_then(Value::as_str)
        .and_then(uncropped)
    {
        banners.push(json!({"url": first, "id": "banner_uncropped", "preference": -5}));
    }
    let primary = sidebar_renderer(data, "playlistSidebarPrimaryInfoRenderer");
    let playlist_header =
        at(data, &["header", "playlistHeaderRenderer"]).filter(|value| value.is_object());
    let primary_thumbnails: Vec<Value> = primary
        .and_then(|primary| primary.get("thumbnailRenderer"))
        .map(|renderer| {
            [
                "playlistVideoThumbnailRenderer",
                "playlistCustomThumbnailRenderer",
            ]
            .into_iter()
            .flat_map(|key| thumbnails(at(renderer, &[key, "thumbnail"]), "thumbnails"))
            .collect()
        })
        .unwrap_or_default();
    let playlist_thumbnails = thumbnails(
        playlist_header.and_then(|header| {
            at(
                header,
                &[
                    "playlistHeaderBanner",
                    "heroPlaylistThumbnailRenderer",
                    "thumbnail",
                ],
            )
        }),
        "thumbnails",
    );
    let title = metadata
        .and_then(|metadata| metadata.get("title"))
        .filter(|title| truthy(Some(title)))
        .cloned()
        .or_else(|| text_at(data, &["header", "hashtagHeaderRenderer", "hashtag"]).map(Value::from))
        .unwrap_or_else(|| info["id"].clone());
    info.insert("title".into(), title);
    info.insert("availability".into(), tab_availability(data).into());
    let followers = data
        .get("header")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .find_map(|(_, header)| header.get("subscriberCountText"))
        .and_then(|value| count_at(Some(value)))
        .filter(|count| *count != 0)
        .or_else(|| {
            page_header
                .and_then(|header| {
                    at(
                        header,
                        &["metadata", "contentMetadataViewModel", "metadataRows"],
                    )
                })
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|row| row.get("metadataParts").and_then(Value::as_array))
                .flatten()
                .filter_map(|part| at(part, &["text", "content"]).and_then(Value::as_str))
                .find(|text| text.contains("subscribers"))
                .and_then(parse_count)
        });
    info.insert("channel_follower_count".into(), followers.into());
    info.insert(
        "description".into(),
        metadata
            .map(|metadata| {
                metadata
                    .get("description")
                    .cloned()
                    .unwrap_or_else(|| "".into())
            })
            .unwrap_or(Value::Null),
    );
    let tags: Vec<Value> = at(data, &["microformat", "microformatDataRenderer", "tags"])
        .and_then(Value::as_array)
        .map(|tags| tags.iter().filter(|tag| tag.is_string()).cloned().collect())
        .filter(|tags: &Vec<Value>| !tags.is_empty())
        .or_else(|| {
            metadata
                .and_then(|metadata| metadata.get("keywords"))
                .and_then(Value::as_str)
                .filter(|keywords| !keywords.is_empty())
                .and_then(|keywords| crate::config::shlex_split(keywords).ok())
                .map(|words| words.into_iter().map(Value::from).collect())
        })
        .unwrap_or_default();
    info.insert("tags".into(), Value::Array(tags));
    let mut all_thumbnails = if primary_thumbnails.is_empty() {
        playlist_thumbnails
    } else {
        primary_thumbnails
    };
    all_thumbnails.extend(avatar);
    all_thumbnails.extend(banners);
    info.insert("thumbnails".into(), Value::Array(all_thumbnails));
    let handle = metadata
        .and_then(|metadata| {
            metadata
                .get("vanityChannelUrl")
                .and_then(Value::as_str)
                .and_then(handle_from_url)
                .or_else(|| {
                    metadata
                        .get("ownerUrls")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .find_map(handle_from_url)
                })
        })
        .or_else(|| {
            data.get("header")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .find_map(|(_, header)| {
                    header
                        .get("channelHandleText")
                        .and_then(get_text)
                        .and_then(|text| handle_or_none(&text))
                })
        });
    if let Some(handle) = &handle {
        info.insert("uploader_id".into(), handle.clone().into());
        info.insert(
            "uploader_url".into(),
            format!("https://www.youtube.com/{handle}").into(),
        );
    }
    let header_badges = data
        .get("header")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .find_map(|(_, header)| header.get("badges"));
    let verified_image = page_header
        .and_then(|header| {
            at(
                header,
                &["title", "dynamicTextViewModel", "text", "attachmentRuns"],
            )
        })
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|run| at(run, &["element", "type", "imageType", "image", "sources"]))
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|source| at(source, &["clientResource", "imageName"]).and_then(Value::as_str))
        .any(|name| matches!(name, "CHECK_CIRCLE_FILLED" | "AUDIO_BADGE"));
    if badge_kinds(header_badges).contains(&"verified") || verified_image {
        info.insert("channel_is_verified".into(), true.into());
    }
    // Playlist stats: [video count, view count, last updated].
    let stats = [primary, playlist_header]
        .into_iter()
        .flatten()
        .find_map(|source| {
            ["stats", "briefStats", "numVideosText"]
                .iter()
                .find_map(|key| source.get(*key).filter(|value| !value.is_null()))
        });
    let stat = |index: usize| stats.and_then(|stats| stats.get(index));
    let updated = stat(2).and_then(get_text).or_else(|| {
        playlist_header
            .and_then(|header| text_at(header, &["byline", "1", "playlistBylineRenderer", "text"]))
    });
    let modified = updated
        .as_deref()
        .and_then(|text| {
            crate::dates::unified_timestamp(text, true).or_else(|| {
                static TEXT: LazyLock<Regex> = LazyLock::new(|| {
                    Regex::new(r"(?:.+|^)(?:live|premieres|ed|ing)(?:\s*(?:on|for))?\s*(.+\d)")
                        .unwrap()
                });
                let lower = text.to_lowercase();
                TEXT.captures(&lower)
                    .and_then(|found| crate::dates::unified_timestamp(&found[1], true))
            })
        })
        .and_then(crate::dates::strftime_date);
    info.insert("modified_date".into(), modified.into());
    let mut views = count_at(stat(1));
    if views.is_none() {
        views = count_at(playlist_header.and_then(|header| header.get("viewCountText")));
    }
    info.insert("view_count".into(), views.into());
    let mut count = count_at(stat(0));
    if count.is_none() {
        count = count_at(
            playlist_header
                .and_then(|header| at(header, &["byline", "0", "playlistBylineRenderer", "text"])),
        );
    }
    info.insert("playlist_count".into(), count.into());
    if info.get("channel_id").is_none_or(Value::is_null) {
        let owner = playlist_header
            .and_then(|header| header.get("ownerText"))
            .filter(|owner| truthy(Some(owner)))
            .or_else(|| {
                sidebar_renderer(data, "playlistSidebarSecondaryInfoRenderer").and_then(
                    |secondary| at(secondary, &["videoOwner", "videoOwnerRenderer", "title"]),
                )
            });
        let owner_text = owner.and_then(get_text);
        static OTHERS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^by (.+) and \d+ others?$").unwrap());
        let channel = owner_text.map(|text| {
            OTHERS
                .captures(&text)
                .map_or(text.clone(), |found| found[1].to_owned())
        });
        let browse = owner.and_then(|owner| {
            at(
                owner,
                &["runs", "0", "navigationEndpoint", "browseEndpoint"],
            )
        });
        info.insert("channel".into(), channel.into());
        info.insert(
            "channel_id".into(),
            browse
                .and_then(|browse| browse.get("browseId"))
                .and_then(Value::as_str)
                .and_then(ucid_or_none)
                .into(),
        );
        info.insert(
            "uploader_id".into(),
            browse
                .and_then(|browse| browse.get("canonicalBaseUrl"))
                .and_then(Value::as_str)
                .and_then(|path| Url::parse("https://www.youtube.com").ok()?.join(path).ok())
                .and_then(|url| handle_from_url(url.as_str()))
                .into(),
        );
    }
    let uploader = info.get("channel").cloned().unwrap_or(Value::Null);
    info.insert("uploader".into(), uploader);
    let channel_url = info
        .get("channel_id")
        .and_then(Value::as_str)
        .map(|id| format!("https://www.youtube.com/channel/{id}"));
    info.insert("channel_url".into(), channel_url.into());
    let uploader_url = info
        .get("uploader_id")
        .and_then(Value::as_str)
        .map(|handle| format!("https://www.youtube.com/{handle}"));
    info.insert("uploader_url".into(), uploader_url.into());
    info
}

/// A `url` entry for this port's playlist (resolved when processed).
pub(super) fn entry_info(entry: Map<String, Value>) -> Result<VideoInfo> {
    let url_text = entry
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let url = Url::parse(&url_text).map_err(|error| Error::Reported(error.to_string()))?;
    // A shelf's URL has no extractor (any suitable one resolves it).
    let ie_key = entry
        .get("ie_key")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let extractor = match ie_key.as_deref() {
        Some(KEY) => Some(NAME),
        Some(_) => Some("youtube"),
        None => None,
    };
    let mut info = super::super::direct::build_at(url.clone(), &url, String::new());
    info.formats.clear();
    info.direct = None;
    // Else `ie.get_temp_id(url)`.
    info.id = match (entry.get("id").and_then(Value::as_str), ie_key.as_deref()) {
        (Some(id), _) => Some(id.to_owned()),
        (None, Some(KEY)) => url_parts(&url_text).map(|parts| parts.id),
        (None, Some(_)) => super::temp_id(&url_text),
        (None, None) => None,
    }
    .unwrap_or_default();
    info.title = entry
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    info.extra.insert(
        crate::TRANSPARENT.into(),
        json!({
            "url": url_text,
            "force_videoid": null,
            "fields": {},
            "ie_key": ie_key,
            "extractor": extractor,
            "playlist_extractor": [NAME, KEY],
            "entry": Value::Object(entry),
        }),
    );
    Ok(info)
}

/// `_extract_data(fatal=True, webpage_fatal=False)`: the webpage's
/// `ytInitialData` and `ytcfg`, else the `navigation/resolve_url` endpoint's
/// browse response.
/// Without the webpage (`youtubetab:skip=webpage`) only the endpoint is used.
fn page_data(
    client: &Client,
    url: &Url,
    item_id: &str,
    temp_id: &str,
) -> Result<(Value, Map<String, Value>)> {
    let mut ytcfg = Map::new();
    if !skip_webpage() {
        let (data, found) = extract_webpage(client, url, item_id, NAME, false)?;
        ytcfg = found;
        // Reject webpage data if redirected to the home page without
        // explicitly requesting it.
        let home = data.as_ref().is_some_and(|data| {
            tab_renderers(data)
                .iter()
                .find(|tab| truthy(tab.get("selected")))
                .and_then(|tab| tab.get("tabIdentifier"))
                .and_then(Value::as_str)
                == Some("FEwhat_to_watch")
        });
        if url.as_str() != "https://www.youtube.com/feed/recommended"
            && home
            && !compat(&NO_CHANNEL_REDIRECT)
        {
            return Err(fail(
                temp_id,
                "The channel/playlist does not exist and the URL redirected to youtube.com home page",
            ));
        }
        if let Some(data) =
            data.filter(|data| data.as_object().is_some_and(|data| !data.is_empty()))
        {
            return Ok((data, ytcfg));
        }
    }
    report_playlist_authcheck(&ytcfg, true, NAME, temp_id)?;
    let data = tab_endpoint(client, "web", url.as_str(), item_id, &ytcfg)?;
    Ok((data, ytcfg))
}

/// `_extract_webpage(url, item_id, fatal)`: the page's `ytInitialData` (after
/// its alerts, retrying incomplete data) and `ytcfg`. Without `fatal`, errors
/// are warnings and leave no data.
pub(super) fn extract_webpage(
    client: &Client,
    url: &Url,
    item_id: &str,
    extractor: &'static str,
    fatal: bool,
) -> Result<(Option<Value>, Map<String, Value>)> {
    static INITIAL_DATA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:window\s*\[\s*["']ytInitialData["']\s*\]|ytInitialData)\s*="#).unwrap()
    });
    let complete = |data: &Value| {
        [
            "contents",
            "currentVideoEndpoint",
            "onResponseReceivedActions",
        ]
        .iter()
        .any(|key| truthy(data.get(*key)))
    };
    let mut ytcfg = Map::new();
    for attempt in 1..=crate::extractor::extractor_retries().saturating_add(1) {
        let webpage = match super::super::download_webpage(client, url, extractor, item_id) {
            Ok(webpage) => webpage,
            Err(error) => {
                // Network errors other than HTTP 403 and 429 are retried.
                let cause = match &error {
                    Error::ExtractorRequest { source, .. } => match source.as_ref() {
                        source @ (Error::Http(http)
                        | Error::HttpRetryAfter { source: http, .. })
                            if http
                                .status()
                                .is_none_or(|status| !matches!(status, 403 | 429)) =>
                        {
                            Some(crate::upstream_error_text(source))
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(cause) = &cause
                    && attempt <= crate::extractor::extractor_retries()
                {
                    crate::screen::warning(&format!(
                        "[{extractor}] {cause}. Retrying ({attempt}/{})...",
                        crate::retry::Retries(crate::extractor::extractor_retries())
                    ));
                    continue;
                }
                if fatal {
                    return Err(error);
                }
                let mut text = crate::upstream_error_text(&error);
                if cause.is_some() {
                    text.push_str(&format!(
                        ". Giving up after {} retries",
                        crate::retry::Retries(crate::extractor::extractor_retries())
                    ));
                }
                crate::screen::warning(&text);
                return Ok((None, ytcfg));
            }
        };
        ytcfg = watch::extract_ytcfg(&webpage);
        let found = match super::initial_data_script(&webpage)
            .map(|data| Some(Some(data)))
            .unwrap_or_else(|| super::super::search_json(&INITIAL_DATA, &webpage, false))
        {
            Some(Some(found)) => found,
            Some(None) => {
                crate::screen::warning(&format!("[{extractor}] {item_id}: Failed to parse JSON"));
                json!({})
            }
            None => {
                super::super::search_warning(extractor, "yt initial data");
                json!({})
            }
        };
        if let Err(error) = report_alerts(&found, None, false) {
            if fatal {
                return Err(Error::Reported(format!("[{extractor}] {item_id}: {error}")));
            }
            crate::screen::warning(&format!("[{extractor}] {error}"));
            return Ok((Some(found), ytcfg));
        }
        if complete(&found) {
            return Ok((Some(found), ytcfg));
        }
        const INCOMPLETE: &str = "Incomplete yt initial data received";
        if attempt <= crate::extractor::extractor_retries() {
            crate::screen::warning(&format!(
                "[{extractor}] {INCOMPLETE}. Retrying ({attempt}/{})...",
                crate::retry::Retries(crate::extractor::extractor_retries())
            ));
        } else if fatal {
            return Err(Error::Reported(format!(
                "[{extractor}] {item_id}: {INCOMPLETE}; {}",
                crate::BUG_REPORTS_MESSAGE
            )));
        } else {
            // The unexpected error's message carries the bug report hint.
            crate::screen::warning(&format!(
                "[{extractor}] {INCOMPLETE}; {}. Giving up after {} retries",
                crate::BUG_REPORTS_MESSAGE,
                crate::retry::Retries(crate::extractor::extractor_retries())
            ));
        }
    }
    Ok((None, ytcfg))
}

/// `_extract_tab_endpoint(url, item_id, ytcfg, default_client=CLIENT)`: the
/// `navigation/resolve_url` endpoint's browse (or next) response.
fn tab_endpoint(
    client: &Client,
    client_name: &str,
    url: &str,
    item_id: &str,
    ytcfg: &Map<String, Value>,
) -> Result<Value> {
    let mut query = Map::new();
    query.insert("url".into(), url.into());
    let resolved = watch::innertube_api_for(
        client,
        client_name,
        "navigation/resolve_url",
        NAME,
        item_id,
        ytcfg,
        query,
        "Downloading API parameters API JSON",
    )?;
    for (key, endpoint) in [("browseEndpoint", "browse"), ("watchEndpoint", "next")] {
        if let Some(Value::Object(params)) = resolved.get("endpoint").and_then(|e| e.get(key)) {
            return watch::innertube_api_for(
                client,
                client_name,
                endpoint,
                NAME,
                item_id,
                ytcfg,
                params.clone(),
                "Downloading API JSON",
            );
        }
    }
    Err(Error::Reported(format!(
        "[{NAME}] {item_id}: Failed to resolve url (does the playlist exist?)"
    )))
}

/// `_extract_inline_playlist`'s following pages from the `next` endpoint,
/// until `limit` entries or a page without new videos.
fn fetch_inline_pages(
    client: &Client,
    mut state: Value,
    limit: Option<usize>,
    out: &mut Vec<VideoInfo>,
) -> Result<Option<Value>> {
    let playlist_id = state["playlist_id"].as_str().unwrap_or_default().to_owned();
    let ytcfg = state["ytcfg"].as_object().cloned().unwrap_or_default();
    loop {
        if limit.is_some_and(|limit| out.len() >= limit) {
            return Ok(Some(state));
        }
        let playlist = state["playlist"].take();
        let videos = playlist
            .get("contents")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        // `playlist['contents'][-1]['playlistPanelVideoRenderer']...`.
        let endpoint = playlist
            .get("contents")
            .and_then(Value::as_array)
            .and_then(|contents| contents.last())
            .and_then(|last| {
                at(
                    last,
                    &[
                        "playlistPanelVideoRenderer",
                        "navigationEndpoint",
                        "watchEndpoint",
                    ],
                )
            })
            .cloned()
            .unwrap_or(Value::Null);
        let last_id = state["last_id"].clone();
        let pick = |key: &str| {
            endpoint
                .get(key)
                .filter(|value| truthy(Some(value)))
                .cloned()
        };
        let mut query = Map::new();
        query.insert("playlistId".into(), playlist_id.clone().into());
        query.insert("videoId".into(), pick("videoId").unwrap_or(last_id.clone()));
        query.insert("index".into(), pick("index").unwrap_or(videos.into()));
        query.insert("params".into(), pick("params").unwrap_or("OAE%3D".into()));
        let page = state["page"].as_u64().unwrap_or(1);
        let response = watch::innertube_api(
            client,
            "next",
            NAME,
            &format!("{playlist_id} page {page}"),
            &ytcfg,
            state["visitor"].as_str(),
            query,
            "Downloading API JSON",
        )?;
        if let Some(visitor) = watch::visitor_from(&response) {
            state["visitor"] = visitor.into();
        }
        let next = at(
            &response,
            &[
                "contents",
                "twoColumnWatchNextResults",
                "playlist",
                "playlist",
            ],
        )
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or(Value::Null);
        let mut maps = Vec::new();
        playlist_entries(&next, &mut maps);
        let start = maps
            .iter()
            .position(|entry| entry.get("id") == Some(&last_id))
            .map_or(0, |index| index + 1);
        if maps.is_empty() || start >= maps.len() {
            return Ok(None);
        }
        state["last_id"] = maps
            .last()
            .and_then(|entry| entry.get("id"))
            .cloned()
            .into();
        for entry in maps.into_iter().skip(start) {
            let mut entry = entry_info(entry)?;
            if state["music"] == true {
                music_entry(&mut entry);
            }
            out.push(entry);
        }
        state["playlist"] = next;
        state["page"] = (page + 1).into();
    }
}

/// `_report_alerts`: warnings, then the last error as an error.
fn report_alerts(data: &Value, item_id: Option<&str>, once: bool) -> Result<()> {
    let warn = |text: &str| {
        if once {
            crate::screen::warning_once(text);
        } else {
            crate::screen::warning(text);
        }
    };
    let mut errors = Vec::new();
    for alert in data
        .get("alerts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .flat_map(|alert| alert.values())
    {
        let Some(kind) = alert
            .get("type")
            .and_then(Value::as_str)
            .filter(|kind| !kind.is_empty())
        else {
            continue;
        };
        let Some(message) = alert.get("text").and_then(get_text) else {
            continue;
        };
        if kind.eq_ignore_ascii_case("error") {
            errors.push((kind.to_owned(), message));
        } else if !matches!(
            message.as_str(),
            "Unavailable videos will be hidden during playback" | "Unavailable videos are hidden"
        ) {
            warn(&format!("[youtube:tab] YouTube said: {kind} - {message}"));
        }
    }
    if let Some((_, last)) = errors.pop() {
        for (kind, message) in errors {
            warn(&format!("[youtube:tab] YouTube said: {kind} - {message}"));
        }
        let message = format!("YouTube said: {last}");
        return Err(match item_id {
            Some(item_id) => fail(item_id, &message),
            None => Error::Reported(message),
        });
    }
    Ok(())
}

pub struct YoutubeTab {
    pub(crate) no_playlist: bool,
}

impl super::super::Extractor for YoutubeTab {
    fn key(&self) -> &'static str {
        NAME
    }

    fn extract(&self, client: &Client, url: &Url) -> Result<Option<VideoInfo>> {
        match self.extract_result(client, url)? {
            Some(ExtractResult::Video(info)) => Ok(Some(info)),
            Some(ExtractResult::Playlist(_)) | None => Ok(None),
        }
    }

    fn extract_result(&self, client: &Client, url: &Url) -> Result<Option<ExtractResult>> {
        if !suitable(url.as_str()) {
            return Ok(None);
        }
        let input = url;
        // `is_music_url` (`passthrough_smuggled_data`).
        let music = input.host_str() == Some("music.youtube.com");
        let mut url = url.clone();
        let _ = url.set_host(Some("www.youtube.com"));
        let Some(parts) = url_parts(url.as_str()) else {
            return Ok(None);
        };
        crate::screen::set_extractor(NAME);
        super::login(NAME, "")?;
        super::initialize();
        crate::screen::screen(&format!(
            "[{NAME}] Extracting URL: {}",
            crate::screen::extracting_url(input.as_str())
        ));
        let mut result = self.real_extract(client, url, parts, music)?;
        // `passthrough_smuggled_data`: a music URL's URL entries stay music URLs.
        if music && let Some(ExtractResult::Playlist(playlist)) = &mut result {
            for entry in &mut playlist.entries {
                music_entry(entry);
            }
            // Its lazily fetched entries too.
            if let Some(pending) = &mut playlist.pending {
                pending.state["music"] = true.into();
            }
        }
        Ok(result)
    }
}

impl YoutubeTab {
    /// `_real_extract`: also called directly for a channel's extra tabs.
    fn real_extract(
        &self,
        client: &Client,
        url: Url,
        parts: UrlParts,
        music: bool,
    ) -> Result<Option<ExtractResult>> {
        let item_id = parts.id.clone();
        let is_channel = parts.not_channel.is_empty();
        if is_channel && music {
            let target = if let Some(playlist) = item_id.strip_prefix("VL") {
                // Music VL channels have an equivalent playlist.
                Some(format!(
                    "https://music.youtube.com/playlist?list={playlist}"
                ))
            } else if item_id.starts_with("MP") {
                // An album (`/browse/MP…`) resolves to its playlist.
                let browse = format!("https://music.youtube.com/browse/{item_id}");
                let data = tab_endpoint(client, "web_music", &browse, &item_id, &Map::new())?;
                let canonical = at(
                    &data,
                    &["microformat", "microformatDataRenderer", "urlCanonical"],
                )
                .and_then(Value::as_str)
                .ok_or_else(|| fail(&parts.id, "Failed to resolve album to playlist"))?;
                Some(canonical.to_owned())
            } else if parts.channel_type.as_deref() == Some("browse") {
                Some(format!(
                    "https://music.youtube.com/channel/{item_id}{}{}",
                    parts.tab, parts.post
                ))
            } else {
                None
            };
            if let Some(target) = target {
                return Ok(Some(follow(&Url::parse(&target)?)));
            }
        }

        let mut item_id = item_id;
        let original_tab = parts.tab.trim_start_matches('/').to_owned();
        let display_id = format!("{item_id}{}", parts.tab);
        let mut page_url = url.to_string();
        if is_channel && parts.tab.is_empty() && !compat(&NO_CHANNEL_REDIRECT) {
            page_url = format!("{}/videos{}", parts.pre, parts.post);
        }
        if music {
            crate::screen::warning(&format!(
                "[{NAME}] YouTube Music is not directly supported. Redirecting to {page_url}"
            ));
        }
        let query: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(_, value)| !value.is_empty())
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        let first = |key: &str| {
            query
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.clone())
        };
        let (video_id, playlist_id) = (first("v"), first("list"));
        if video_id.is_none() && parts.not_channel.starts_with("watch") {
            let Some(playlist_id) = playlist_id else {
                return Err(fail(&parts.id, "A video URL was given without video ID"));
            };
            crate::screen::warning(&format!(
                "[youtube:tab] A video URL was given without video ID. Trying to download playlist {playlist_id}"
            ));
            let target = Url::parse(&format!(
                "https://www.youtube.com/playlist?list={playlist_id}"
            ))?;
            return super::super::Extractor::extract_result(self, client, &target);
        }
        // `_yes_playlist`: a video ID without a playlist ID is the video.
        if let (None, Some(video_id)) = (&playlist_id, &video_id) {
            let target = Url::parse(&format!("https://www.youtube.com/watch?v={video_id}"))?;
            return Ok(Some(follow(&target)));
        }
        if let (Some(playlist_id), Some(video_id)) = (&playlist_id, &video_id) {
            if self.no_playlist {
                crate::screen::screen(&format!(
                    "[{NAME}] Downloading just the video {video_id} because of --no-playlist"
                ));
                let target = Url::parse(&format!("https://www.youtube.com/watch?v={video_id}"))?;
                return Ok(Some(follow(&target)));
            }
            crate::screen::screen(&format!(
                "[{NAME}] Downloading playlist {playlist_id} - add --no-playlist to download just the video {video_id}"
            ));
        }
        let fetch_url = Url::parse(&page_url)?;
        let (mut data, mut ytcfg) = page_data(client, &fetch_url, &display_id, &parts.id)?;
        // A conditional redirect to the regional channel.
        if let Some(redirect) = data
            .get("onResponseReceivedActions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find_map(|action| {
                at(
                    action,
                    &[
                        "navigateAction",
                        "endpoint",
                        "commandMetadata",
                        "webCommandMetadata",
                        "url",
                    ],
                )
                .and_then(Value::as_str)
            })
            .filter(|_| !compat(&NO_CHANNEL_REDIRECT))
        {
            let target = Url::parse("https://www.youtube.com")?.join(redirect)?;
            let target = format!("{target}{}{}", parts.tab, parts.post);
            crate::screen::screen(&format!(
                "[{NAME}] This playlist is likely not available in your region. Following conditional redirect to {target}"
            ));
            return super::super::Extractor::extract_result(self, client, &Url::parse(&target)?);
        }
        let tabs = tab_renderers(&data);
        // `extra_tabs` and their outer playlist's `metadata`.
        let mut extra_tabs: Vec<String> = Vec::new();
        let mut outer_metadata: Option<Map<String, Value>> = None;
        if is_channel && !tabs.is_empty() && !compat(&NO_CHANNEL_REDIRECT) {
            let selected = tabs
                .iter()
                .find(|tab| truthy(tab.get("selected")))
                .ok_or_else(|| fail(&parts.id, "Unable to find selected tab"))?;
            let (selected_id, selected_name) = tab_id_and_name(selected);
            crate::screen::extractor_debug(&format!(
                "Selected tab: '{selected_id}' ({selected_name}), Requested tab: '{original_tab}'"
            ));
            // `/about` is no longer a tab.
            if original_tab == "about" {
                return Ok(Some(empty_playlist(&item_id, &data, &page_url)?));
            }
            if original_tab.is_empty() && !selected_name.is_empty() {
                crate::screen::screen(&format!(
                    "[{NAME}] Downloading all uploads of the channel. To download only the videos in a specific tab, pass the tab's URL"
                ));
                let has = |id: &str| tabs.iter().any(|tab| tab_id_and_name(tab).0 == id);
                for tab in ["streams", "shorts"] {
                    if has(tab) {
                        extra_tabs.push(format!("{}/{tab}{}", parts.pre, parts.post));
                    }
                }
                if !extra_tabs.is_empty() && selected_id != "videos" {
                    // Shorts/live tabs without a videos tab.
                    outer_metadata = Some(tab_metadata(&item_id, &data));
                    page_url = format!("{}{}", parts.pre, parts.post);
                    data = Value::Null;
                } else if selected_id != "videos" {
                    if !item_id.starts_with("UC") {
                        return Ok(Some(empty_playlist(&item_id, &data, &page_url)?));
                    }
                    // Topic channels have no /videos: use their uploads playlist.
                    let uploads = format!("UU{}", &item_id[2..]);
                    let uploads_url = format!("https://www.youtube.com/playlist?list={uploads}");
                    match page_data(client, &Url::parse(&uploads_url)?, &uploads, &uploads) {
                        Ok((found, found_ytcfg)) => {
                            data = found;
                            if ytcfg.is_empty() {
                                ytcfg = found_ytcfg;
                            }
                            item_id = uploads.clone();
                            page_url = uploads_url;
                            crate::screen::screen(&format!(
                                "[{NAME}] The channel does not have a videos, shorts, or live tab. Redirecting to playlist {uploads} instead"
                            ));
                        }
                        Err(_) => return Ok(Some(empty_playlist(&item_id, &data, &page_url)?)),
                    }
                }
            } else if (if original_tab.is_empty() {
                "videos"
            } else {
                &original_tab
            }) != selected_id
            {
                if original_tab == "live" {
                    return Err(Error::Reported(format!(
                        "[youtube:tab] {item_id}: The channel is not currently live"
                    )));
                }
                if !selected_name.is_empty() {
                    return Err(fail(
                        &parts.id,
                        &format!("This channel does not have a {original_tab} tab"),
                    ));
                }
                page_url = format!("{}{}", parts.pre, parts.post);
            }
        }
        // `_reload_with_unavailable_videos`.
        let is_playlist = truthy(at(&data, &["metadata", "playlistMetadataRenderer"]))
            || truthy(at(&data, &["header", "playlistHeaderRenderer"]));
        let is_playlist = is_playlist && !compat(&NO_UNAVAILABLE_VIDEOS);
        if is_playlist {
            let mut query = Map::new();
            query.insert("params".into(), "wgYCCAA=".into());
            query.insert("browseId".into(), format!("VL{item_id}").into());
            let visitor = watch::visitor_from(&data)
                .or_else(|| watch::visitor_from(&Value::Object(ytcfg.clone())));
            let reloaded = browse(
                client,
                &display_id,
                &ytcfg,
                visitor.as_deref(),
                query,
                "Redownloading playlist API JSON with unavailable videos",
            )?;
            if truthy(reloaded.get("contents")) {
                data = reloaded;
            }
        }
        report_alerts(&data, Some(&parts.id), true)?;
        let tabs = tab_renderers(&data);
        let mut results: Vec<ExtractResult> = Vec::new();
        if !tabs.is_empty() {
            let mut metadata = tab_metadata(&item_id, &data);
            let selected = tabs
                .iter()
                .find(|tab| truthy(tab.get("selected")))
                .ok_or_else(|| fail(&parts.id, "Unable to find selected tab"))?;
            let mut title = metadata
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            for key in ["title", "expandedText"] {
                if let Some(text) = selected
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                {
                    title.push_str(&format!(" - {text}"));
                }
            }
            metadata.insert("title".into(), title.clone().into());
            let id = metadata
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(&item_id)
                .to_owned();
            let visitor = watch::visitor_from(&data)
                .or_else(|| watch::visitor_from(&Value::Object(ytcfg.clone())));
            let (entries, pending) = tab_entries(selected, &id, &ytcfg, visitor);
            let entries = entries
                .into_iter()
                .map(entry_info)
                .collect::<Result<Vec<_>>>()?;
            let mut result = tab_playlist(metadata, entries, &page_url, true)?;
            if let ExtractResult::Playlist(playlist) = &mut result {
                playlist.pending = pending.map(|state| crate::PendingEntries { state });
            }
            results.push(result);
        }
        // With `--playlist-items 0`, the extra tabs stay `url` entries (after
        // the selected tab's playlist); otherwise they are extracted, as
        // users expect all video IDs even with `--flat-playlist`.
        let mut tab_entries = Vec::new();
        for tab_url in &extra_tabs {
            let tab_url = Url::parse(tab_url)?;
            if compat(&PLAYLIST_ITEMS_ZERO) {
                tab_entries.push(tab_url);
                continue;
            }
            let Some(tab_parts) = url_parts(tab_url.as_str()) else {
                continue;
            };
            if let Some(result) = self.real_extract(client, tab_url, tab_parts, false)? {
                results.push(result);
            }
        }
        if results.len() + tab_entries.len() == 1 {
            return Ok(match tab_entries.pop() {
                Some(tab_url) => Some(follow(&tab_url)),
                None => results.pop(),
            });
        }
        if !results.is_empty() || !tab_entries.is_empty() {
            let mut metadata = outer_metadata.unwrap_or_else(|| tab_metadata(&item_id, &data));
            // `playlist_result(entries, item_id, **metadata)`: the item ID.
            metadata.insert("id".into(), item_id.clone().into());
            let uploads_url = match metadata.get("channel_id").and_then(Value::as_str) {
                Some(channel) if channel.starts_with("UC") => {
                    format!("https://www.youtube.com/playlist?list=UU{}", &channel[2..])
                }
                _ => "the Uploads (UU) playlist URL".into(),
            };
            crate::screen::screen(&format!(
                "[{NAME}] Downloading as multiple playlists, separated by tabs. To download as a single playlist instead, pass {uploads_url}"
            ));
            let nested = results
                .into_iter()
                .map(|result| match result {
                    ExtractResult::Playlist(playlist) => Ok(playlist),
                    ExtractResult::Video(_) => Err(Error::UnsupportedYoutube(
                        "a channel tab that is not a playlist".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            let tab_entries = tab_entries
                .iter()
                .map(|tab_url| {
                    entry_info(url_result(
                        tab_url.as_str(),
                        Some(KEY),
                        None,
                        None,
                        Map::new(),
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            let ExtractResult::Playlist(mut outer) =
                tab_playlist(metadata, tab_entries, url.as_str(), false)?
            else {
                unreachable!("tab_playlist builds a playlist");
            };
            outer.nested = nested;
            return Ok(Some(ExtractResult::Playlist(outer)));
        }
        // An inline (watch page) playlist that links to its playlist page.
        if let Some(playlist) = at(
            &data,
            &[
                "contents",
                "twoColumnWatchNextResults",
                "playlist",
                "playlist",
            ],
        )
        .filter(|value| value.is_object())
        {
            let target = at(
                playlist,
                &["endpoint", "commandMetadata", "webCommandMetadata", "url"],
            )
            .and_then(Value::as_str)
            .and_then(|path| Url::parse(&page_url).ok()?.join(path).ok());
            let playlist_id = playlist
                .get("playlistId")
                .and_then(Value::as_str)
                .unwrap_or(&item_id);
            static UNVIEWABLE: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"^(?:MLCT|RLTD[\w-]{22})$").unwrap());
            if let Some(target) = target
                && target.as_str() != page_url
                && !UNVIEWABLE.is_match(playlist_id)
            {
                return super::super::Extractor::extract_result(self, client, &target);
            }
            // `_extract_inline_playlist` (mixes): the page's videos, then
            // `next` pages as the playlist is processed.
            let title = playlist
                .get("title")
                .and_then(Value::as_str)
                .or_else(|| at(&data, &["titleText", "simpleText"]).and_then(Value::as_str))
                .filter(|title| !title.is_empty());
            let mut maps = Vec::new();
            playlist_entries(playlist, &mut maps);
            let visitor = watch::visitor_from(&data)
                .or_else(|| watch::visitor_from(&Value::Object(ytcfg.clone())));
            let last_id = maps.last().and_then(|entry| entry.get("id")).cloned();
            let pending = (!maps.is_empty()).then(|| {
                json!({
                    "kind": "inline",
                    "playlist_id": playlist_id,
                    "playlist": playlist,
                    "ytcfg": ytcfg,
                    "visitor": visitor,
                    "last_id": last_id,
                    "page": 1,
                })
            });
            let entries = maps
                .into_iter()
                .map(entry_info)
                .collect::<Result<Vec<_>>>()?;
            let mut metadata = Map::new();
            metadata.insert("id".into(), playlist_id.into());
            if let Some(title) = title {
                metadata.insert("title".into(), title.into());
            }
            let mut result = tab_playlist(metadata, entries, url.as_str(), false)?;
            if let ExtractResult::Playlist(playlist) = &mut result {
                playlist.pending = pending.map(|state| crate::PendingEntries { state });
            }
            return Ok(Some(result));
        }
        let current = at(&data, &["currentVideoEndpoint", "watchEndpoint", "videoId"])
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or(video_id);
        if let Some(video_id) = current {
            if parts.tab != "/live" {
                crate::screen::warning(&format!(
                    "[youtube:tab] Unable to recognize playlist. Downloading just video {video_id}"
                ));
            }
            let target = Url::parse(&format!("https://www.youtube.com/watch?v={video_id}"))?;
            return Ok(Some(follow(&target)));
        }
        Err(fail(&parts.id, "Unable to recognize tab page"))
    }
}

/// An `ExtractorError` with `extract`'s temporary ID.
fn fail(item_id: &str, message: &str) -> Error {
    Error::Reported(format!("[{NAME}] {item_id}: {message}"))
}

/// `_extract_tab_id_and_name`: the tab's ID (from its URL, else its
/// identifier, else its name) and lowercase name.
fn tab_id_and_name(tab: &Value) -> (String, String) {
    let name = tab
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let url = at(
        tab,
        &["endpoint", "commandMetadata", "webCommandMetadata", "url"],
    )
    .and_then(Value::as_str)
    .and_then(|path| Url::parse("https://www.youtube.com").ok()?.join(path).ok());
    let from_url = url
        .and_then(|url| url_parts(url.as_str()))
        .map(|parts| parts.tab.trim_start_matches('/').to_owned())
        .filter(|tab| !tab.is_empty());
    let id = from_url.or_else(|| {
        tab.get("tabIdentifier")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    });
    let id = match id {
        Some(id) if id == "TAB_ID_SPONSORSHIPS" => "membership".into(),
        Some(id) => id,
        None => {
            if !name.is_empty() {
                crate::screen::extractor_debug(&format!(
                    "Falling back to selected tab name: {name}"
                ));
            }
            match name.as_str() {
                "home" => "featured".into(),
                "live" => "streams".into(),
                _ => name.clone(),
            }
        }
    };
    (id, name)
}

/// `_empty_playlist`: the tab metadata without entries.
fn empty_playlist(item_id: &str, data: &Value, page_url: &str) -> Result<ExtractResult> {
    let mut metadata = tab_metadata(item_id, data);
    // `playlist_result(entries, item_id, **metadata)`.
    metadata.insert("id".into(), item_id.into());
    tab_playlist(metadata, Vec::new(), page_url, false)
}

/// `playlist_result(entries, **metadata)` with upstream's
/// `extractor_key`/`extractor`/`webpage_url` update.
pub(super) fn tab_playlist(
    metadata: Map<String, Value>,
    entries: Vec<VideoInfo>,
    page_url: &str,
    updated: bool,
) -> Result<ExtractResult> {
    let keys: Vec<String> = metadata.keys().cloned().collect();
    let text = |key: &str| {
        metadata
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let (id, title) = (text("id"), text("title"));
    let mut extra = metadata;
    extra.shift_remove("id");
    extra.shift_remove("title");
    extra.insert(
        crate::info_order::INFO_SHAPE.into(),
        format!(
            "{};{}",
            if updated {
                "youtube-tab"
            } else {
                "youtube-tab-plain"
            },
            keys.join(",")
        )
        .into(),
    );
    Ok(ExtractResult::Playlist(PlaylistInfo {
        id,
        title,
        webpage_url: Url::parse(page_url)?,
        extractor: NAME.into(),
        extractor_key: KEY.into(),
        nested: Vec::new(),
        pending: None,
        entries,
        extra,
    }))
}

/// `_smuggle`: a `www`/`music.youtube.com` URL entry on `music.youtube.com`.
fn music_entry(entry: &mut VideoInfo) {
    let Some(marker) = entry.extra.get_mut(crate::TRANSPARENT) else {
        return;
    };
    let music = |value: &mut Value| {
        let Some(mut url) = value.as_str().and_then(|text| Url::parse(text).ok()) else {
            return;
        };
        if matches!(
            url.host_str(),
            Some("www.youtube.com" | "music.youtube.com")
        ) {
            let _ = url.set_host(Some("music.youtube.com"));
            *value = url.as_str().into();
        }
    };
    if let Some(url) = marker.get_mut("url") {
        music(url);
    }
    if let Some(url) = marker
        .get_mut("entry")
        .and_then(|entry| entry.get_mut("url"))
    {
        music(url);
    }
}

/// `url_result(url, YoutubeIE)`: followed by the downloader.
pub(super) fn follow(target: &Url) -> ExtractResult {
    let mut info = super::super::direct::build_at(target.clone(), target, String::new());
    info.formats.clear();
    info.direct = None;
    info.extra
        .insert(crate::FOLLOW_URL.into(), target.as_str().into());
    ExtractResult::Video(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_label_durations_survive_case_changing_characters() {
        let video = |label: &str| {
            extract_video(&json!({
                "videoId": "BaW_jenozKc",
                "title": {"accessibility": {"accessibilityData": {"label": label}}},
            }))
        };
        // Lowercasing changes these characters' lengths.
        for label in [
            "K\u{20ac} ago",
            "\u{1e9e}\u{20ac}ago",
            "\u{130}\u{130}\u{130}\u{130}ago\u{20ac}",
        ] {
            video(label);
        }
        assert_eq!(
            video("Title \u{130}\u{130} 2 years AGO 3 minutes, 5 seconds")["duration"],
            185
        );
    }

    #[test]
    fn tab_urls_exclude_single_videos_and_reserved_paths() {
        assert!(suitable("https://www.youtube.com/playlist?list=PLx"));
        assert!(suitable(
            "https://www.youtube.com/watch?v=BaW_jenozKc&list=PLx"
        ));
        assert!(suitable("https://www.youtube.com/@handle/videos"));
        assert!(suitable(
            "https://www.youtube.com/channel/UC0123456789abcdefghijkl"
        ));
        assert!(!suitable("https://www.youtube.com/watch?v=BaW_jenozKc"));
        assert!(!suitable("https://www.youtube.com/shorts/BaW_jenozKc"));
        assert!(!suitable("https://www.youtube.com/results?search_query=x"));
        let parts = url_parts("https://www.youtube.com/@handle/shorts?x=1").unwrap();
        assert_eq!(
            (parts.id.as_str(), parts.tab.as_str()),
            ("@handle", "/shorts")
        );
        assert_eq!(parts.post, "?x=1");
    }

    #[test]
    fn video_durations_fall_back_to_the_accessibility_label() {
        let entry = extract_video(&json!({
            "videoId": "BaW_jenozKc",
            "title": {"accessibility": {"accessibilityData": {
                "label": "Title by Someone 3 days ago 2 minutes, 5 seconds 10 views"
            }}},
        }));
        assert_eq!(entry["duration"], json!(125));
    }
}
