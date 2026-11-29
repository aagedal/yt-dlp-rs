//! Upstream `ScreenRecIE` (`yt_dlp/extractor/screenrec.py`): a share page's
//! `var vars` (`clip_id`) or `var params` (`live_id`), the WebVideoCore
//! `xmlClipPath` XML (HLS URL and metadata), and OpenGraph thumbnail fallback.
use super::clyp::key_error;
use super::{
    Extractor, dict_info, download_webpage, download_xml, extract_m3u8_fatal_master,
    search_json_detailed, search_warning, update_url_query,
};
use crate::extractor::UrlRegex;
use crate::{Error, Result, VideoInfo};
use regex::Regex;
use reqwest::blocking::Client;
use serde_json::Value;
use std::sync::LazyLock;
use url::Url;

pub struct ScreenRec;

const NAME: &str = "ScreenRec";

static VALID_URL: LazyLock<UrlRegex> =
    LazyLock::new(|| UrlRegex::ascii(r"^https?://(?:www\.)?screenrec\.com/share/(?P<id>\w{10})"));
static VARS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"var\s+vars\s*=").unwrap());
static PARAMS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"var\s+params\s*=").unwrap());

/// `_match_id`.
pub fn suitable(url: &str) -> bool {
    VALID_URL.is_match(url)
}

/// Find the first child element of `node` whose tag name matches `tag`.
fn child_by_tag<'a>(node: roxmltree::Node<'a, 'a>, tag: &str) -> Option<roxmltree::Node<'a, 'a>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == tag)
}

/// First non-empty text of a direct child element named `tag`.
fn child_text(node: roxmltree::Node<'_, '_>, tag: &str) -> Option<String> {
    node.children()
        .filter(|child| child.is_element() && child.tag_name().name() == tag)
        .find_map(|child| child.text().filter(|text| !text.is_empty()))
        .map(str::to_owned)
}

impl Extractor for ScreenRec {
    fn key(&self) -> &'static str {
        NAME
    }

    fn extract(&self, client: &Client, url: &Url) -> Result<Option<VideoInfo>> {
        let Some(found) = VALID_URL.captures(url.as_str()) else {
            return Ok(None);
        };
        let id = found["id"].to_owned();
        crate::screen::set_extractor(NAME);
        crate::screen::screen(&format!(
            "[{NAME}] Extracting URL: {}",
            crate::screen::extracting_url(url.as_str())
        ));
        let webpage = download_webpage(client, url, NAME, &id)?;

        let vars = match search_json_detailed(&VARS, &webpage, &crate::js_to_json::js_to_json) {
            Some(Ok(value)) => Some(value),
            Some(Err(error)) => {
                let cause = error.map_or_else(String::new, |error| {
                    format!(
                        " (caused by JSONDecodeError({}))",
                        crate::batch::py_repr(&error)
                    )
                });
                crate::screen::warning(&format!(
                    "[{NAME}] {id}: Unable to extract player vars - Failed to parse JSON: {id}: Failed to parse JSON{cause}; {}",
                    crate::BUG_REPORTS_MESSAGE
                ));
                None
            }
            None => {
                search_warning(NAME, "player vars");
                None
            }
        };
        let clip_id = vars
            .as_ref()
            .and_then(|value| value.get("clip_id"))
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let clip_id = match clip_id {
            Some(clip_id) => clip_id,
            None => {
                let params = match search_json_detailed(
                    &PARAMS,
                    &webpage,
                    &crate::js_to_json::js_to_json,
                ) {
                    Some(Ok(value)) => value,
                    Some(Err(error)) => {
                        let cause = error.map_or_else(String::new, |error| {
                            format!(
                                " (caused by JSONDecodeError({}))",
                                crate::batch::py_repr(&error)
                            )
                        });
                        return Err(Error::Reported(format!(
                            "[{NAME}] {id}: Unable to extract player params - Failed to parse JSON: {id}: Failed to parse JSON{cause}; {}",
                            crate::BUG_REPORTS_MESSAGE
                        )));
                    }
                    None => {
                        return Err(Error::Reported(format!(
                            "[{NAME}] {id}: Unable to extract player params; {}",
                            crate::BUG_REPORTS_MESSAGE
                        )));
                    }
                };
                match params.get("live_id") {
                    Some(Value::String(live_id)) => live_id.clone(),
                    Some(Value::Number(live_id)) => live_id.to_string(),
                    Some(_) => {
                        return Err(Error::UnsupportedHtml5(
                            "ScreenRec non-scalar live_id values are not supported natively".into(),
                        ));
                    }
                    None => return Err(key_error(&id, "live_id")),
                }
            }
        };

        let api = update_url_query(
            &Url::parse("https://service.webvideocore.net/")?,
            &[
                ("l", "info"),
                ("a", "xmlClipPath"),
                ("page_url", url.as_str()),
                ("clip_id", &clip_id),
                ("version", "5"),
                ("preview", "0"),
                ("timezone_offset", "0"),
                ("init", "true"),
            ],
        );
        let xml_text = download_xml(client, &api, NAME, &id)?;
        let doc = roxmltree::Document::parse(&xml_text).map_err(|error| {
            Error::Reported(format!(
                "[{NAME}] {id}: Failed to parse XML (caused by {error}); {}",
                crate::BUG_REPORTS_MESSAGE
            ))
        })?;
        let root = doc.root_element();
        let info_node = child_by_tag(root, "info");
        let m3u8_url = info_node
            .and_then(|info| child_text(info, "url"))
            .ok_or_else(|| {
                Error::Reported(format!(
                    "[{NAME}] {id}: Unable to extract m3u8 URL; {}",
                    crate::BUG_REPORTS_MESSAGE
                ))
            })?;
        let metadata = info_node.and_then(|info| child_by_tag(info, "meta"));

        let manifest = Url::parse(&m3u8_url)?;
        let mut stream = extract_m3u8_fatal_master(client, &manifest, NAME, &id, None, false)?;
        // Upstream calls `_extract_m3u8_formats(m3u8_url, video_id)` with
        // `ext=None`, so a media-only playlist keeps `determine_ext(m3u8_url)`.
        if let Some(ext) = super::direct::determine_ext(&m3u8_url) {
            for format in &mut stream.formats {
                if format
                    .extra
                    .get(crate::info_order::FORMAT_SHAPE)
                    .and_then(Value::as_str)
                    == Some("hls-media")
                    && format.ext == "mp4"
                {
                    format.ext = ext.clone();
                }
            }
        }
        let thumbnail = metadata
            .and_then(|meta| child_text(meta, "clip_image"))
            .or_else(|| {
                let value = crate::html::og_search_property(&webpage, "image");
                if value.is_none() {
                    search_warning(NAME, "thumbnail URL");
                }
                value
            });

        let mut fields = vec![
            ("id", Value::from(id)),
            ("formats", Value::Null),
            ("thumbnail", thumbnail.map_or(Value::Null, Value::from)),
        ];
        if let Some(meta) = metadata {
            if let Some(date) = child_text(meta, "clip_date_created")
                .and_then(|text| crate::dates::unified_strdate(&text, false))
            {
                fields.push(("upload_date", date.into()));
            }
            if let Some(description) =
                child_text(meta, "clip_long_descr").or_else(|| child_text(meta, "clip_descr"))
            {
                fields.push(("description", description.into()));
            }
            if let Some(title) = child_text(meta, "clip_title") {
                fields.push(("title", title.into()));
            }
        }
        Ok(Some(dict_info(url, (NAME, NAME), fields, stream.formats)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_follow_upstream_valid_url() {
        assert!(suitable("https://screenrec.com/share/DasLtbknYo"));
        assert!(!suitable("https://screenrec.com/share/short"));
    }
}
