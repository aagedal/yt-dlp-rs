//! Upstream `XHamsterIE` and `XHamsterUserIE` (`yt_dlp/extractor/xhamster.py`):
//! a video page's `window.initials` JSON (its `sources`, the xPlayer HLS and
//! standard sources, some of them hex-ciphered with the site's byte
//! generators) and a user's `/videos` pages. The page's old layout (without
//! `initials`) is not supported natively.
use super::{Extractor, dict_format, dict_info, download_webpage_handle};
use crate::extractor::UrlRegex;
use crate::{Error, ExtractResult, PlaylistInfo, Result, VideoInfo};
use regex::Regex;
use reqwest::blocking::Client;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::LazyLock;
use url::Url;

pub struct XHamster;
pub struct XHamsterUser;

const NAME: &str = "XHamster";
const USER_NAME: &str = "XHamsterUser";

const DOMAINS: &str =
    r"(?:xhamster\.(?:com|one|desi)|xhms\.pro|xhamster\d+\.(?:com|desi)|xhday\.com|xhvid\.com)";

static VALID_URL: LazyLock<UrlRegex> = LazyLock::new(|| {
    UrlRegex::ascii(&format!(
        r"^https?://(?:[^/?#]+\.)?{DOMAINS}/(?:movies/(?P<id>[\dA-Za-z]+)/(?P<display_id>[^/]*)\.html|videos/(?P<display_id_2>[^/]*)-(?P<id_2>[\dA-Za-z]+))"
    ))
});
static USER_URL: LazyLock<UrlRegex> = LazyLock::new(|| {
    UrlRegex::ascii(&format!(
        r"^https?://(?:[^/?#]+\.)?{DOMAINS}/(?:(?P<user>users)|creators)/(?P<id>[^/?#&]+)"
    ))
});
static MOBILE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(https?://(?:.+?\.)?)m\.").unwrap());
static ERROR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<div[^>]+id=["']videoClosed["'][^>]*>(.+?)</div>"#).unwrap());
static INITIALS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"window\.initials\s*=\s*(\{.+?\})\s*;\s*</script>|window\.initials\s*=\s*(\{.+?\})\s*;",
    )
    .unwrap()
});
static HEIGHT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+)[pP]").unwrap());
static ENTRY_TAG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(<a[^>]+class=["'].*?\bvideo-thumb__image-container[^>]+>)"#).unwrap()
});
static NEXT_PAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<a[^>]+data-page=["']next[^>]+>"#).unwrap());

/// `_match_valid_url` of [`XHamster`].
pub fn suitable(url: &str) -> bool {
    VALID_URL.is_match(url)
}

/// `_match_valid_url` of [`XHamsterUser`].
pub fn user_suitable(url: &str) -> bool {
    USER_URL.is_match(url)
}

const TABLE: &[u8; 64] = b"mK5kEwoGMevnTQcqLdYz-jt394J6xy_10hSIPAROBW8lCUrZiHVDp2gNufsbX7aF";
const KEY: u32 = 1_237_489_019;
const ORDER: [u8; 6] = [4, 5, 1, 0, 2, 3];

/// `_ByteGenerator`: the site's keystream algorithms 0 to 5 (`uint32` state).
struct ByteGenerator {
    algorithm: u8,
    state: u32,
}

impl ByteGenerator {
    fn new(algorithm: u8, seed: u32) -> Option<Self> {
        (0..=5).contains(&algorithm).then_some(Self {
            algorithm,
            state: seed,
        })
    }

    fn next_byte(&mut self) -> u8 {
        (self.step() & 0xFF) as u8
    }

    fn step(&mut self) -> u32 {
        let s = self.state;
        match self.algorithm {
            0 => {
                let s = s.wrapping_add(0x8164_d35d);
                self.state = s;
                let e = (s ^ (s >> 15)).wrapping_mul(0x37c8_2373);
                let e = (e ^ (e >> 13)).wrapping_mul(0x0a49_55d1);
                e ^ (e >> 16)
            }
            1 => {
                let s = s.wrapping_mul(0xc256_9a5d).wrapping_add(0x0299_b133);
                self.state = s;
                (s ^ (s >> 17)) >> (((s >> 28) + 8) % 32)
            }
            2 => {
                let s = s.wrapping_add(0x697d_0bb7);
                self.state = s;
                let e = s ^ (s << 7);
                (e ^ (e >> 11)).wrapping_mul(0xfb43_a483) >> 19
            }
            3 => {
                let s = s.wrapping_add(0xe593_9839);
                self.state = s;
                let e = (s.rotate_left(11) ^ s).wrapping_add(0x2965_c351);
                (e ^ (e >> 12)).wrapping_mul(0x0228_ce65) >> 21
            }
            4 => {
                let s = s.wrapping_mul(0xaada_d1e9).wrapping_add(0xec5e_86a1);
                self.state = s;
                (s ^ (s >> 13)).rotate_left((32 - (s >> 27)) % 32)
            }
            _ => {
                let s = s.wrapping_add(0xa645_b893);
                self.state = s;
                let e = s.wrapping_mul(0x6a07_7c9d);
                let e = (e ^ (e >> 16)).wrapping_mul(0xd6ea_4269);
                let sum = u64::from(e ^ (e >> 12)) + u64::from(s >> 7);
                (sum >> 8) as u32
            }
        }
    }
}

/// `_decipher_format_url`: custom-alphabet base64 + keystream decryption.
fn decipher_format_url(format_url: &str, format_id: &str) -> Option<String> {
    let mut byte_data = Vec::with_capacity(format_url.len() * 3 / 4);
    for chunk in format_url.as_bytes().chunks(4) {
        let mut value: u32 = 0;
        for i in 0..4 {
            let byte = chunk.get(i).copied().unwrap_or(TABLE[0]);
            let Some(digit) = TABLE.iter().position(|&b| b == byte) else {
                crate::screen::warning(&format!(
                    "[{NAME}] Skipping format \"{format_id}\": Invalid token"
                ));
                return None;
            };
            value = (value << 6) | (digit as u32);
        }
        let bytes = value.to_be_bytes();
        // `to_bytes(3, 'big')[:len(group) - 1]`.
        let take = chunk.len().saturating_sub(1);
        byte_data.extend_from_slice(&bytes[1..1 + take]);
    }
    if byte_data.len() <= 4 {
        crate::screen::warning(&format!(
            "[{NAME}] Skipping format \"{format_id}\": Invalid token"
        ));
        return None;
    }
    let tail = &byte_data[byte_data.len() - 4..];
    let seed = u32::from_le_bytes([tail[0], tail[1], tail[2], tail[3]]) ^ KEY;
    let algo_index = ((seed.wrapping_mul(0xe898_0ba3) >> 16) % 6) as usize;
    let algo_id = ORDER[algo_index];
    let Some(mut generator) = ByteGenerator::new(algo_id, seed.wrapping_add(KEY)) else {
        crate::screen::warning(&format!(
            "[{NAME}] Skipping format \"{format_id}\": Unknown algorithm ID \"{algo_id}\""
        ));
        return None;
    };
    let mut output: Vec<u8> = byte_data[..byte_data.len() - 4]
        .iter()
        .map(|byte| byte ^ generator.next_byte())
        .collect();
    output.pop();
    if let Ok(decoded) = std::str::from_utf8(&output)
        && let Some(url) = super::json_ld::url_or_none(decoded)
    {
        return Some(url.to_owned());
    }
    crate::screen::warning(&format!(
        "[{NAME}] Skipping format \"{format_id}\": Unable to decipher URL"
    ));
    None
}

/// `url_result(url, ie=...)` as a playlist entry (its `ie_key` only).
fn url_entry(target: &str) -> Result<VideoInfo> {
    let url = Url::parse(target)?;
    let mut info = super::direct::build_at(url.clone(), &url, String::new());
    info.formats.clear();
    info.direct = None;
    let mut entry = Map::new();
    entry.insert("ie_key".into(), NAME.into());
    entry.insert("_type".into(), "url".into());
    entry.insert("url".into(), target.into());
    info.extra.insert(
        crate::TRANSPARENT.into(),
        json!({
            "url": target,
            "force_videoid": null,
            "fields": {},
            "ie_key": NAME,
            "extractor": NAME,
            "entry": Value::Object(entry),
        }),
    );
    Ok(info)
}

/// `_fixup_formats`: the codec named by the URL's `.av1.`/`.h264.` segment.
fn codec_of(format_url: &str) -> Option<&'static str> {
    ["av1", "h264"]
        .into_iter()
        .find(|codec| format_url.contains(&format!(".{codec}.")))
}

/// `_extract_m3u8_formats(url, video_id, 'mp4', m3u8_id='hls')`.
fn master_formats(client: &Client, format_url: &str, video_id: &str) -> Vec<crate::VideoFormat> {
    let Ok(manifest) = Url::parse(format_url) else {
        return Vec::new();
    };
    super::extract_m3u8_master_optional(
        client,
        &manifest,
        NAME,
        video_id,
        Some("hls"),
        false,
        false,
    )
    .map(|info| info.formats)
    .unwrap_or_default()
}

/// `int_or_none(search(r'^(\d+)[pP]', quality))`.
fn height_of(quality: &str) -> Value {
    HEIGHT
        .captures(quality)
        .and_then(|found| found[1].parse::<i64>().ok())
        .map_or(Value::Null, Value::from)
}

/// `dict_get`-style lookup of a JSON object by key.
fn object<'a>(value: &'a Value, key: &str) -> Option<&'a Map<String, Value>> {
    value.get(key).and_then(Value::as_object)
}

impl Extractor for XHamster {
    fn key(&self) -> &'static str {
        NAME
    }

    fn extract(&self, client: &Client, url: &Url) -> Result<Option<VideoInfo>> {
        let Some(found) = VALID_URL.captures(url.as_str()) else {
            return Ok(None);
        };
        let video_id = found
            .name("id")
            .or_else(|| found.name("id_2"))
            .map_or(String::new(), |m| m.as_str().to_owned());
        let display_id = found
            .name("display_id")
            .or_else(|| found.name("display_id_2"))
            .map_or(Value::Null, |m| m.as_str().into());
        crate::screen::set_extractor(NAME);
        crate::screen::screen(&format!(
            "[{NAME}] Extracting URL: {}",
            crate::screen::extracting_url(url.as_str())
        ));

        let desktop_url = Url::parse(&MOBILE.replace(url.as_str(), "$1"))?;
        let (webpage, final_url) = {
            let _impersonate = crate::impersonate::attempt(crate::impersonate::ANY, |message| {
                crate::screen::warning_once(&format!("[{NAME}] {message}"));
            });
            download_webpage_handle(client, &desktop_url, NAME, &video_id)?
        };

        if let Some(error) = ERROR.captures(&webpage) {
            return Err(Error::Reported(crate::html::clean_html(&error[1])));
        }
        let age_limit = crate::html::rta_search(&webpage);

        let initials: Map<String, Value> = INITIALS
            .captures(&webpage)
            .and_then(|found| found.get(1).or_else(|| found.get(2)))
            .and_then(|text| serde_json::from_str::<Value>(text.as_str()).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        if initials.is_empty() {
            return Err(Error::UnsupportedHtml5(
                "XHamster pages without window.initials (the old layout) are not supported natively"
                    .into(),
            ));
        }
        let video = initials.get("videoModel").cloned().unwrap_or(Value::Null);
        let title = video.get("title").cloned().unwrap_or(Value::Null);

        let mut formats: Vec<crate::VideoFormat> = Vec::new();
        let mut format_urls: HashSet<String> = HashSet::new();
        let referer = final_url.as_str();
        let http_headers = || json!({ "Referer": referer });
        // `download` sizes by quality, from `video['sources']`.
        let mut format_sizes: Map<String, Value> = Map::new();
        let sources = object(&video, "sources").cloned().unwrap_or_default();
        if let Some(download) = sources.get("download").and_then(Value::as_object) {
            for (quality, format_dict) in download {
                if let Some(size) = format_dict.get("size").and_then(Value::as_f64) {
                    format_sizes.insert(quality.clone(), size.into());
                }
            }
        }
        let size_of = |quality: &str| format_sizes.get(quality).cloned().unwrap_or(Value::Null);

        for (format_id, formats_dict) in &sources {
            let Some(formats_dict) = formats_dict.as_object() else {
                continue;
            };
            for (quality, format_item) in formats_dict {
                // The download links are generated on demand; skipped.
                if format_id == "download" {
                    continue;
                }
                let Some(format_url) = format_item.as_str().and_then(super::json_ld::url_or_none)
                else {
                    continue;
                };
                if !format_urls.insert(format_url.clone()) {
                    continue;
                }
                let ext = super::direct::determine_ext(&format_url).unwrap_or_else(|| "mp4".into());
                let mut fields = vec![
                    ("format_id", format!("{format_id}-{quality}").into()),
                    ("url", format_url.as_str().into()),
                    ("ext", ext.into()),
                    ("height", height_of(quality)),
                    ("filesize", size_of(quality)),
                    ("http_headers", http_headers()),
                ];
                if let Some(codec) = codec_of(&format_url) {
                    fields.push(("vcodec", codec.into()));
                }
                formats.push(dict_format(fields, NAME, &video_id)?);
            }
        }

        if let Some(xplayer_sources) = initials
            .get("xplayerSettings")
            .and_then(|settings| object(settings, "sources"))
        {
            if let Some(hls_sources) = xplayer_sources.get("hls").and_then(Value::as_object) {
                for key in ["url", "fallback"] {
                    let Some(hls_url) = hls_sources.get(key).and_then(Value::as_str) else {
                        continue;
                    };
                    let Some(hls_url) = decipher_format_url(hls_url, &format!("hls-{key}")) else {
                        continue;
                    };
                    if !format_urls.insert(hls_url.clone()) {
                        continue;
                    }
                    formats.extend(master_formats(client, &hls_url, &video_id));
                }
            }
            if let Some(standard_sources) =
                xplayer_sources.get("standard").and_then(Value::as_object)
            {
                for (identifier, formats_list) in standard_sources {
                    let Some(formats_list) = formats_list.as_array() else {
                        continue;
                    };
                    for standard_format in formats_list {
                        let Some(standard_format) = standard_format.as_object() else {
                            continue;
                        };
                        for key in ["url", "fallback"] {
                            let Some(standard_url) =
                                standard_format.get(key).and_then(Value::as_str)
                            else {
                                continue;
                            };
                            let quality = text_or_none(standard_format.get("quality"))
                                .or_else(|| text_or_none(standard_format.get("label")))
                                .unwrap_or_default();
                            // `join_nonempty(identifier, quality)`.
                            let format_id = [identifier.as_str(), quality.as_str()]
                                .iter()
                                .filter(|part| !part.is_empty())
                                .copied()
                                .collect::<Vec<_>>()
                                .join("-");
                            let Some(standard_url) = decipher_format_url(standard_url, &format_id)
                            else {
                                continue;
                            };
                            if !format_urls.insert(standard_url.clone()) {
                                continue;
                            }
                            let ext = super::direct::determine_ext(&standard_url)
                                .unwrap_or_else(|| "mp4".into());
                            if ext == "m3u8" {
                                formats.extend(master_formats(client, &standard_url, &video_id));
                                continue;
                            }
                            let mut fields = vec![
                                ("format_id", format_id.as_str().into()),
                                ("url", standard_url.as_str().into()),
                                ("ext", ext.as_str().into()),
                                ("height", height_of(&quality)),
                                ("filesize", size_of(&quality)),
                                ("http_headers", http_headers()),
                            ];
                            if let Some(codec) = codec_of(&standard_url) {
                                fields.push(("vcodec", codec.into()));
                            }
                            formats.push(dict_format(fields, NAME, &video_id)?);
                        }
                    }
                }
            }
        }

        let categories = video
            .get("categories")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|category| category.get("name").and_then(Value::as_str))
                    .map(Value::from)
                    .collect::<Vec<_>>()
            });
        let uploader_url = object(&video, "author")
            .and_then(|author| author.get("pageURL"))
            .and_then(Value::as_str)
            .and_then(super::json_ld::url_or_none);
        let uploader_id = uploader_url
            .as_deref()
            .map(|url| url.rsplit('/').next().unwrap_or_default().to_owned());
        let rating = |key: &str| {
            object(&video, "rating")
                .and_then(|rating| rating.get(key))
                .map_or(Value::Null, |value| {
                    super::streamable::int_or_none(Some(value))
                })
        };
        let int = |key: &str| super::streamable::int_or_none(video.get(key));
        let fields = vec![
            ("id", video_id.as_str().into()),
            ("display_id", display_id),
            ("title", title),
            (
                "description",
                video.get("description").cloned().unwrap_or(Value::Null),
            ),
            ("timestamp", int("created")),
            (
                "uploader",
                object(&video, "author")
                    .and_then(|author| author.get("name"))
                    .and_then(Value::as_str)
                    .map_or(Value::Null, Value::from),
            ),
            (
                "uploader_url",
                uploader_url.as_deref().map_or(Value::Null, Value::from),
            ),
            (
                "uploader_id",
                uploader_id.as_deref().map_or(Value::Null, Value::from),
            ),
            (
                "thumbnail",
                video.get("thumbURL").cloned().unwrap_or(Value::Null),
            ),
            ("duration", int("duration")),
            ("view_count", int("views")),
            ("like_count", rating("likes")),
            ("dislike_count", rating("dislikes")),
            ("comment_count", int("comments")),
            ("age_limit", age_limit.map_or(Value::from(18), Value::from)),
            ("categories", categories.map_or(Value::Null, Value::Array)),
            ("formats", Value::Null),
        ];
        let mut info = dict_info(url, (NAME, NAME), fields, formats);
        info.format_sort_fields = vec!["res".into(), "proto:m3u8".into(), "tbr".into()];
        Ok(Some(info))
    }
}

/// `str_or_none` of a JSON scalar.
fn text_or_none(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

impl Extractor for XHamsterUser {
    fn key(&self) -> &'static str {
        USER_NAME
    }

    fn extract(&self, _client: &Client, _url: &Url) -> Result<Option<VideoInfo>> {
        Ok(None)
    }

    fn extract_result(&self, client: &Client, url: &Url) -> Result<Option<ExtractResult>> {
        let Some(found) = USER_URL.captures(url.as_str()) else {
            return Ok(None);
        };
        let is_user = found.name("user").is_some();
        let user_id = found["id"].to_owned();
        crate::screen::set_extractor(USER_NAME);
        crate::screen::screen(&format!(
            "[{USER_NAME}] Extracting URL: {}",
            crate::screen::extracting_url(url.as_str())
        ));
        let (prefix, suffix) = if is_user {
            ("users", "videos")
        } else {
            ("creators", "exclusive")
        };
        let mut next_page_url = format!("https://xhamster.com/{prefix}/{user_id}/{suffix}/1");
        let mut entries = Vec::new();
        loop {
            let page_target = Url::parse(&next_page_url)?;
            let (page, _) = download_webpage_handle(client, &page_target, USER_NAME, &user_id)?;
            for tag in ENTRY_TAG.captures_iter(&page) {
                let attrs = crate::html_elements::extract_attributes(&tag[1]);
                let Some(video_url) = attrs
                    .get("href")
                    .and_then(Value::as_str)
                    .and_then(super::json_ld::url_or_none)
                else {
                    continue;
                };
                if !suitable(&video_url) {
                    continue;
                }
                entries.push(url_entry(&video_url)?);
            }
            let Some(next) = NEXT_PAGE.captures(&page) else {
                break;
            };
            let attrs = crate::html_elements::extract_attributes(&next[0]);
            let Some(href) = attrs
                .get("href")
                .and_then(Value::as_str)
                .and_then(super::json_ld::url_or_none)
            else {
                break;
            };
            next_page_url = href;
        }

        Ok(Some(ExtractResult::Playlist(PlaylistInfo {
            id: user_id,
            title: String::new(),
            webpage_url: url.clone(),
            extractor: USER_NAME.into(),
            extractor_key: USER_NAME.into(),
            nested: Vec::new(),
            pending: None,
            entries,
            extra: untitled_extra(),
        })))
    }
}

/// Playlist without a title: upstream's dict keeps only `id` of the title keys.
fn untitled_extra() -> Map<String, Value> {
    let mut extra = Map::new();
    extra.insert(
        crate::info_order::INFO_SHAPE.into(),
        "playlist-dict;id".into(),
    );
    extra
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_follow_upstream_valid_url() {
        assert!(suitable(
            "https://xhamster.com/videos/femaleagent-shy-beauty-takes-the-bait-1509445"
        ));
        assert!(suitable(
            "https://xhamster.com/movies/2221348/britney_spears.html"
        ));
        assert!(user_suitable(
            "https://xhamster.com/users/netvideogirls/videos"
        ));
        assert!(user_suitable("https://xhamster.com/creators/firatkaan"));
        assert!(!user_suitable("https://xhamster.com/"));
    }

    #[test]
    fn byte_generator_and_decipher_round_trip() {
        assert!(ByteGenerator::new(6, 0).is_none());
        let seed: u32 = 0x1234_5678;
        let algo_id = ORDER[((seed.wrapping_mul(0xe898_0ba3) >> 16) % 6) as usize];
        let mut enc = ByteGenerator::new(algo_id, seed.wrapping_add(KEY)).unwrap();
        let mut plain = b"https://video.example.test/v.mp4\0".to_vec();
        for b in &mut plain {
            *b ^= enc.next_byte();
        }
        plain.extend_from_slice(&(seed ^ KEY).to_le_bytes());
        let mut encoded = String::new();
        for chunk in plain.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
            let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
            let val = (b0 << 16) | (b1 << 8) | b2;
            let count = chunk.len() + 1;
            for i in 0..count {
                let shift = 18 - i * 6;
                encoded.push(char::from(TABLE[((val >> shift) & 0x3F) as usize]));
            }
        }
        assert_eq!(
            decipher_format_url(&encoded, "h264-720p").as_deref(),
            Some("https://video.example.test/v.mp4")
        );
    }
}
