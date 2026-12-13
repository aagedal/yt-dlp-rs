//! Upstream `CanalAlphaIE` (`yt_dlp/extractor/canalalpha.py`): Canal Alpha
//! videos from the `api.canalalpha.ch/v1/media/{id}` API: its MP4 files and
//! non-fatal HLS and DASH manifests, with the title, description, poster,
//! timestamp and duration.
use super::{Extractor, dict_format, dict_info, download_json};
use crate::extractor::UrlRegex;
use crate::{Error, Result, VideoInfo};
use reqwest::blocking::Client;
use serde_json::Value;
use std::sync::LazyLock;
use url::Url;

pub struct CanalAlpha;

const NAME: &str = "CanalAlpha";

static VALID_URL: LazyLock<UrlRegex> = LazyLock::new(|| {
    UrlRegex::ascii(r"^https?://(?:www\.)?canalalpha\.ch/play/[^/]+/[^/]+/(?P<id>\d+)/?.*")
});

/// `_match_id`.
pub fn suitable(url: &str) -> bool {
    VALID_URL.is_match(url)
}

fn key_error(id: &str, key: &str) -> Error {
    Error::Reported(format!(
        "{id}: An extractor error has occurred. (caused by KeyError('{key}')); {}",
        crate::BUG_REPORTS_MESSAGE
    ))
}

fn int_or_none(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|v| v.trunc() as i64)),
        Value::String(text) => text.trim().parse().ok(),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

impl Extractor for CanalAlpha {
    fn key(&self) -> &'static str {
        NAME
    }

    fn extract(&self, client: &Client, url: &Url) -> Result<Option<VideoInfo>> {
        let Some(found) = VALID_URL.captures(url.as_str()) else {
            return Ok(None);
        };
        let video_id = found["id"].to_owned();
        crate::screen::set_extractor(NAME);
        crate::screen::screen(&format!(
            "[{NAME}] Extracting URL: {}",
            crate::screen::extracting_url(url.as_str())
        ));
        let api = Url::parse(&format!("https://api.canalalpha.ch/v1/media/{video_id}"))?;
        let response = download_json(client, &api, NAME, &video_id)?;
        let data = response
            .get("data")
            .ok_or_else(|| key_error(&video_id, "data"))?;
        let manifests = data
            .pointer("/video/manifests")
            .filter(|value| value.is_object());
        let mut formats = Vec::new();
        let mut subtitles = crate::Subtitles::default();
        if let Some(Value::Array(videos)) = data.pointer("/video/mp4") {
            for video in videos {
                let Some(source) = video
                    .get("$url")
                    .and_then(Value::as_str)
                    .and_then(super::json_ld::url_or_none)
                else {
                    continue;
                };
                let mut fields = vec![("url", Value::from(source)), ("ext", "mp4".into())];
                if let Some(width) = int_or_none(video.pointer("/res/width")) {
                    fields.push(("width", width.into()));
                }
                if let Some(height) = int_or_none(video.pointer("/res/height")) {
                    fields.push(("height", height.into()));
                }
                formats.push(dict_format(fields, NAME, &video_id)?);
            }
        }
        let manifest = |key: &str| {
            manifests
                .and_then(|manifests| manifests.get(key))
                .filter(|value| super::nuxt::truthy(value))
                .and_then(Value::as_str)
                .and_then(|value| Url::parse(value).ok())
        };
        if let Some(hls) = manifest("hls")
            && let Some(stream) = super::extract_m3u8_master_optional(
                client,
                &hls,
                NAME,
                &video_id,
                Some("hls"),
                true,
                false,
            )
        {
            formats.extend(stream.formats);
            super::html5::merge_subtitles(&mut subtitles, stream.subtitles);
        }
        if let Some(dash) = manifest("dash")
            && let Some(stream) = super::extract_mpd_optional_note(
                client,
                &dash,
                NAME,
                &video_id,
                Some("dash"),
                "Downloading MPD manifest",
            )
        {
            formats.extend(stream.formats);
            super::html5::merge_subtitles(&mut subtitles, stream.subtitles);
        }
        let mut fields: Vec<(&str, Value)> = vec![
            ("id", video_id.into()),
            ("formats", Value::Null),
            ("subtitles", Value::Null),
        ];
        if let Some(title) = data.get("title").and_then(Value::as_str) {
            fields.push(("title", title.trim().into()));
        }
        if let Some(description) = ["longDesc", "shortDesc"]
            .iter()
            .filter_map(|key| data.get(*key).and_then(Value::as_str))
            .map(crate::html::clean_html)
            .next()
        {
            fields.push(("description", description.into()));
        }
        if let Some(poster) = data
            .get("poster")
            .and_then(Value::as_str)
            .and_then(super::json_ld::url_or_none)
        {
            fields.push(("thumbnail", poster.into()));
        }
        if let Some(timestamp) = ["webPublishAt", "featuredAt", "diffusionDate"]
            .iter()
            .filter_map(|key| data.get(*key).and_then(Value::as_str))
            .find_map(|date| crate::dates::unified_timestamp(date, true))
        {
            fields.push(("timestamp", timestamp.into()));
        }
        if let Some(duration) = int_or_none(data.pointer("/video/duration")) {
            fields.push(("duration", duration.into()));
        }
        let mut info = dict_info(url, (NAME, NAME), fields, formats);
        info.subtitles = subtitles;
        Ok(Some(info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_follow_upstream_valid_url() {
        assert!(suitable(
            "https://www.canalalpha.ch/play/le-journal/episode/24520/jeudi-28-octobre-2021"
        ));
        assert!(!suitable("https://www.canalalpha.ch/play/le-journal/"));
    }
}
