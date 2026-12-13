//! Upstream `URPlayIE` (`yt_dlp/extractor/urplay.py`): UR Play and UR Skola
//! programs from the page's JSON-LD `VideoObject` metadata and the media API's
//! HLS playlist (with Sweden geo-restriction detection on HTTP 403).
use super::{Extractor, dict_info, direct, extract_m3u8_fatal_master};
use crate::extractor::UrlRegex;
use crate::{Error, Result, VideoInfo};
use reqwest::blocking::Client;
use serde_json::{Map, Value};
use std::sync::LazyLock;
use url::Url;

pub struct UrPlay;

const NAME: &str = "URPlay";

static VALID_URL: LazyLock<UrlRegex> = LazyLock::new(|| {
    UrlRegex::ascii(
        r"^https?://(?:www\.)?ur(?:play|skola)\.se/(?:program|Produkter)/(?P<id>[0-9]+)",
    )
});

/// `_match_id`.
pub fn suitable(url: &str) -> bool {
    VALID_URL.is_match(url)
}

fn extractor_error(id: &str, cause: &str) -> Error {
    Error::Reported(format!(
        "{id}: An extractor error has occurred. (caused by {cause}); {}",
        crate::BUG_REPORTS_MESSAGE
    ))
}

fn unsupported(what: &str) -> Error {
    Error::UnsupportedHtml5(format!("URPlay {what} are not supported natively"))
}

/// `_search_json_ld(webpage, video_id, expected_type='VideoObject', fatal=False)`.
fn video_object(webpage: &str) -> Map<String, Value> {
    for item in super::json_ld::yield_json_ld(webpage) {
        let Some(context) = item.get("@context").cloned() else {
            continue;
        };
        let graph = item.as_object().is_some_and(|object| {
            object.len() == 2 && object.contains_key("@context") && object.contains_key("@graph")
        });
        let candidates: Vec<Value> = if graph {
            match &item["@graph"] {
                Value::Array(children) => children.clone(),
                other => vec![other.clone()],
            }
        } else {
            vec![item]
        };
        for mut candidate in candidates {
            if !candidate.is_object() {
                continue;
            }
            let is_video = match candidate.get("@type") {
                Some(Value::String(kind)) => kind == "VideoObject",
                Some(Value::Array(kinds)) => kinds.iter().any(|kind| kind == "VideoObject"),
                _ => false,
            };
            if !is_video {
                continue;
            }
            if let Some(object) = candidate.as_object_mut() {
                object.entry("@context").or_insert_with(|| context.clone());
            }
            return super::json_ld::json_ld(&candidate);
        }
    }
    Map::new()
}

impl Extractor for UrPlay {
    fn key(&self) -> &'static str {
        NAME
    }

    fn geo(&self) -> crate::geo::GeoContext {
        crate::geo::GeoContext::no_bypass(&["SE"])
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
        let page = Url::parse(
            &url.as_str()
                .replace("skola.se/Produkter", "play.se/program"),
        )?;
        let webpage = match super::download_webpage(client, &page, NAME, &video_id) {
            Ok(page) => page,
            Err(Error::ExtractorRequest { source, .. }) => {
                crate::screen::warning(&format!(
                    "[{NAME}] {video_id}: Unable to download webpage: {}",
                    crate::upstream_error_text(&source)
                ));
                String::new()
            }
            Err(error) => {
                crate::screen::warning(&format!(
                    "[{NAME}] {video_id}: Unable to download webpage: {}",
                    crate::upstream_error_text(&error)
                ));
                String::new()
            }
        };
        let metadata = video_object(&webpage);
        if metadata.is_empty() {
            crate::screen::warning(&format!(
                "[{NAME}] unable to extract JSON-LD ; {}",
                crate::BUG_REPORTS_MESSAGE
            ));
        }

        let api = Url::parse(&format!(
            "https://media-api.urplay.se/config-streaming/v1/urplay/sources/{video_id}"
        ))?;
        crate::screen::screen(&format!("[{NAME}] {video_id}: Downloading JSON metadata"));
        let mut response = direct::request_expecting(client, &api, &[], &[403]).map_err(
            |source| match source {
                Error::Http(_) | Error::HttpRetryAfter { .. } | Error::HttpStatus { .. } => {
                    Error::ExtractorRequest {
                        extractor: NAME,
                        id: video_id.clone(),
                        what: "JSON metadata",
                        source: Box::new(source),
                    }
                }
                other => other,
            },
        )?;
        let status = response.status();
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut response, &mut raw).map_err(Error::ExtractionRead)?;
        let decoded =
            super::decode_content(response.headers(), raw).map_err(Error::ExtractionRead)?;
        let body = String::from_utf8_lossy(&decoded).into_owned();
        if status.as_u16() == 403 {
            if let Ok(value) = serde_json::from_str::<Value>(&body)
                && let Some(message) = value.get("message").and_then(Value::as_str)
                && message.to_lowercase().contains("sweden")
            {
                return Err(Error::Reported(format!(
                    "[{NAME}] {video_id}: {}",
                    crate::geo::restricted(
                        "This video is not available from your location due to geo restriction",
                        &["SE"],
                    )
                )));
            }
            return Err(Error::Reported(format!(
                "[{NAME}] {video_id}: Unable to download JSON metadata: HTTP Error 403: Forbidden (caused by <HTTPError 403: Forbidden>)"
            )));
        }
        let sources: Value = crate::json::from_str(&body).map_err(|_| {
            let reason = crate::json::python_decode_error_text(&body)
                .unwrap_or_else(|| "Expecting value: line 1 column 1 (char 0)".into());
            Error::Reported(format!(
                "[{NAME}] {video_id}: Failed to parse JSON (caused by JSONDecodeError({})); {}",
                crate::batch::py_repr(&reason),
                crate::BUG_REPORTS_MESSAGE
            ))
        })?;
        let sources_map = sources
            .get("sources")
            .ok_or_else(|| extractor_error(&video_id, "KeyError('sources')"))?;
        let hls_value = sources_map
            .get("hls")
            .ok_or_else(|| extractor_error(&video_id, "KeyError('hls')"))?;
        let hls_url = hls_value
            .as_str()
            .ok_or_else(|| unsupported("non-string HLS URLs"))?;
        let stream =
            extract_m3u8_fatal_master(client, &Url::parse(hls_url)?, NAME, &video_id, None, true)?;
        let mut fields: Vec<(&str, Value)> = vec![
            ("id", Value::from(video_id)),
            ("formats", Value::Null),
            ("subtitles", Value::Null),
        ];
        for (key, value) in &metadata {
            fields.push((key.as_str(), value.clone()));
        }
        let mut info = dict_info(url, (NAME, NAME), fields, stream.formats);
        info.subtitles = stream.subtitles;
        Ok(Some(info))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_follow_upstream_valid_url() {
        assert!(suitable(
            "https://urplay.se/program/203704-ur-samtiden-livet-universum-och-rymdens-markliga-musik-om-vetenskap-kritiskt-tankande-och-motstand"
        ));
        assert!(suitable(
            "https://urskola.se/Produkter/190031-Tripp-Trapp-Trad-Sovkudde"
        ));
        assert!(!suitable("https://urplay.se/serie/1"));
    }
}
