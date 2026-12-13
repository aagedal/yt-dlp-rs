//! Requests as upstream's urllib handler sends them. The client follows no
//! redirects itself (`Policy::none`); [`send`] follows them here, like
//! yt-dlp's `RedirectHandler` over urllib's `HTTPRedirectHandler`, so each
//! hop's headers can be written in http.client's order: `Host` first. hyper
//! appends `Host` after every other header, and some Cloudflare rules refuse
//! that (Dailymotion's manifests answer 403, issue #74).
use crate::{Error, Result};
use reqwest::{
    Method, StatusCode,
    blocking::{Client, Request, RequestBuilder, Response},
    header::{
        AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HOST, HeaderMap, HeaderValue,
        LOCATION, PROXY_AUTHORIZATION, TRANSFER_ENCODING, WWW_AUTHENTICATE,
    },
};
use std::collections::HashMap;

/// urllib's `HTTPRedirectHandler.max_redirections` (distinct URLs) and
/// `max_repeats` (visits to one URL).
const MAX_REDIRECTIONS: usize = 10;
const MAX_REPEATS: usize = 4;

/// Send `request`, following redirects until `interrupted`.
pub(super) fn send(request: RequestBuilder, interrupted: &dyn Fn() -> bool) -> Result<Response> {
    let (client, request) = request.build_split();
    follow(&client, request.map_err(Error::http)?, interrupted)
}

fn follow(
    client: &Client,
    mut request: Request,
    interrupted: &dyn Fn() -> bool,
) -> Result<Response> {
    let mut visited: HashMap<url::Url, usize> = HashMap::new();
    loop {
        // A body that cannot be sent twice ends the chain at its redirect,
        // as in reqwest.
        let retry = request.try_clone();
        let response = client.execute(host_first(request)).map_err(Error::http)?;
        let status = response.status();
        if !matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            return Ok(response);
        }
        let Some(target) = response
            .headers()
            .get(LOCATION)
            .and_then(|location| response.url().join(&quote(location.as_bytes())).ok())
        else {
            return Ok(response);
        };
        // urllib refuses to follow anything but http, https and ftp; the
        // port does not support ftp.
        match target.scheme() {
            "http" | "https" => {}
            "ftp" => return Err(Error::UnsupportedScheme("ftp".into())),
            _ => {
                return Err(Error::HttpStatus {
                    status: status.as_u16(),
                    reason: reason(&response),
                    redirect_loop: false,
                });
            }
        }
        let Some(mut next) = retry else {
            return Ok(response);
        };
        // `http_error_302`'s loop check.
        if visited.get(&target).copied().unwrap_or(0) >= MAX_REPEATS
            || visited.len() >= MAX_REDIRECTIONS
        {
            return Err(Error::HttpStatus {
                status: status.as_u16(),
                reason: reason(&response),
                redirect_loop: true,
            });
        }
        *visited.entry(target.clone()).or_default() += 1;
        // The caller already reported the interrupt; send no further hop.
        if interrupted() {
            return Err(Error::ExtractionCancelled);
        }
        redirect(&mut next, status, &target);
        crate::control::rescope(&mut next);
        request = next;
    }
}

/// The server's reason phrase (`Response.reason`), or the status's own.
fn reason(response: &Response) -> String {
    match response.extensions().get::<hyper::ext::ReasonPhrase>() {
        Some(reason) => String::from_utf8_lossy(reason.as_bytes()).into_owned(),
        None => response
            .status()
            .canonical_reason()
            .unwrap_or("")
            .to_owned(),
    }
}

/// `quote(location, encoding="iso-8859-1", safe=string.punctuation)`:
/// `Location`'s raw bytes with spaces, controls and non-ASCII bytes
/// percent-encoded.
fn quote(location: &[u8]) -> String {
    let mut quoted = String::with_capacity(location.len());
    for &byte in location {
        if byte.is_ascii_alphanumeric() || byte.is_ascii_punctuation() {
            quoted.push(char::from(byte));
        } else {
            quoted.push_str(&format!("%{byte:02X}"));
        }
    }
    quoted
}

/// Upstream `_should_strip_sensitive_headers(old_url, new_url)`:
/// strip `Authorization` on cross-origin redirects, allowing `http -> https`
/// (and `80 -> 443`) upgrades on the same host.
fn should_strip_sensitive_headers(old: &url::Url, new: &url::Url) -> bool {
    if old.host_str() != new.host_str() {
        return true;
    }
    if old.scheme() != new.scheme() && !(old.scheme() == "http" && new.scheme() == "https") {
        return true;
    }
    let old_port = old.port_or_known_default();
    let new_port = new.port_or_known_default();
    old_port != new_port
        && !(old.scheme() == "http"
            && new.scheme() == "https"
            && old_port == Some(80)
            && new_port == Some(443))
}

/// `RedirectHandler.redirect_request`: the next hop of `request`.
fn redirect(request: &mut Request, status: StatusCode, target: &url::Url) {
    let strip_auth = should_strip_sensitive_headers(request.url(), target);
    let headers = request.headers_mut();
    // Set explicitly or not, the jar adds its own cookies for the target,
    // and Proxy-Authorization is never forwarded across redirects.
    headers.remove(COOKIE);
    headers.remove(PROXY_AUTHORIZATION);
    // Credentials an extractor set for this request stay with its origin
    // (allowing http -> https upgrades); global `--add-headers`, which
    // the client adds to every request, go to every host, as upstream's do.
    if strip_auth {
        for name in [AUTHORIZATION, WWW_AUTHENTICATE] {
            headers.remove(name);
        }
    }
    // `get_redirect_method`; a changed method drops the payload.
    let method = request.method().clone();
    let changed = if (status == StatusCode::SEE_OTHER && method != Method::HEAD)
        || (matches!(status.as_u16(), 301 | 302) && method == Method::POST)
    {
        Method::GET
    } else {
        method.clone()
    };
    if changed != method {
        *request.method_mut() = changed;
        *request.body_mut() = None;
        let headers = request.headers_mut();
        for name in [CONTENT_LENGTH, CONTENT_TYPE, TRANSFER_ENCODING] {
            headers.remove(name);
        }
    }
    *request.url_mut() = target.clone();
}

/// `request` with `Host` as its first header (http.client's `putrequest`),
/// unless a caller set one.
fn host_first(mut request: Request) -> Request {
    let url = request.url();
    let Some(host) = url.host_str() else {
        return request;
    };
    let host = match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    };
    let Ok(host) = HeaderValue::from_str(&host) else {
        return request;
    };
    let old = std::mem::take(request.headers_mut());
    let mut headers = HeaderMap::with_capacity(old.len() + 1);
    match old.get(HOST) {
        Some(value) => headers.insert(HOST, value.clone()),
        None => headers.insert(HOST, host),
    };
    let mut name = None;
    for (key, value) in old {
        // `HeaderMap::into_iter` names only a name's first value.
        if let Some(key) = key {
            name = Some(key);
        }
        let key = name.clone().expect("the first entry has a name");
        if key != HOST {
            headers.append(key, value);
        }
    }
    *request.headers_mut() = headers;
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_comes_first_with_a_non_default_port() {
        let client = Client::new();
        let request = client
            .get("http://example.test:8080/path")
            .header("X-Custom", "1")
            .header("Accept", "a")
            .header("Accept", "b")
            .build()
            .unwrap();
        let request = host_first(request);
        let names: Vec<_> = request.headers().keys().map(|n| n.as_str()).collect();
        assert_eq!(names, ["host", "x-custom", "accept"]);
        assert_eq!(request.headers()[HOST], "example.test:8080");
        let accept: Vec<_> = request.headers().get_all("accept").iter().collect();
        assert_eq!(accept, ["a", "b"]);
    }

    #[test]
    fn a_caller_host_is_kept_and_moved_first() {
        let request = Client::new()
            .get("https://example.test/")
            .header("X-Custom", "1")
            .header(HOST, "other.test")
            .build()
            .unwrap();
        let request = host_first(request);
        let names: Vec<_> = request.headers().keys().map(|n| n.as_str()).collect();
        assert_eq!(names, ["host", "x-custom"]);
        assert_eq!(request.headers()[HOST], "other.test");
    }

    #[test]
    fn locations_are_quoted_like_urllib() {
        assert_eq!(quote(b"/a b"), "/a%20b");
        assert_eq!(quote("/café?x=1#y".as_bytes()), "/caf%C3%A9?x=1#y");
        assert_eq!(quote(b"/%41\xff\t"), "/%41%FF%09");
    }

    #[test]
    fn redirects_change_the_method_like_upstream() {
        let client = Client::new();
        let target = url::Url::parse("https://other.test/next").unwrap();
        for (method, status, expected) in [
            (Method::POST, 301, Method::GET),
            (Method::POST, 302, Method::GET),
            (Method::POST, 303, Method::GET),
            (Method::PUT, 303, Method::GET),
            (Method::HEAD, 303, Method::HEAD),
            (Method::POST, 307, Method::POST),
            (Method::POST, 308, Method::POST),
            (Method::PUT, 301, Method::PUT),
        ] {
            let mut request = client
                .request(method.clone(), "https://example.test/")
                .header(COOKIE, "a=1")
                .header(AUTHORIZATION, "secret")
                .header(CONTENT_TYPE, "text/plain")
                .header("X-Custom", "1")
                .body("data")
                .build()
                .unwrap();
            redirect(&mut request, StatusCode::from_u16(status).unwrap(), &target);
            assert_eq!(request.method(), expected, "{method} {status}");
            assert_eq!(request.url(), &target);
            let headers = request.headers();
            assert!(!headers.contains_key(COOKIE));
            assert!(!headers.contains_key(AUTHORIZATION));
            assert!(headers.contains_key("x-custom"));
            let kept = expected == method;
            assert_eq!(request.body().is_some(), kept, "{method} {status}");
            assert_eq!(
                headers.contains_key(CONTENT_TYPE),
                kept,
                "{method} {status}"
            );
        }
    }

    #[test]
    fn redirects_strip_auth_and_proxy_auth_like_upstream() {
        let client = Client::new();
        for (from, to, keep_auth) in [
            ("https://example.test/a", "https://example.test/b", true),
            ("http://example.test/a", "https://example.test/b", true),
            ("https://example.test/a", "http://example.test/b", false),
            (
                "http://example.test:80/a",
                "http://example.test:443/b",
                false,
            ),
            (
                "https://example.test:80/a",
                "https://example.test:443/b",
                false,
            ),
            ("https://example.test/a", "https://other.test/b", false),
            (
                "https://example.test:8443/a",
                "https://example.test:9443/b",
                false,
            ),
        ] {
            let mut request = client
                .get(from)
                .header(AUTHORIZATION, "Bearer secret")
                .header(PROXY_AUTHORIZATION, "Basic proxy")
                .build()
                .unwrap();
            let target = url::Url::parse(to).unwrap();
            redirect(&mut request, StatusCode::FOUND, &target);
            assert!(
                !request.headers().contains_key(PROXY_AUTHORIZATION),
                "Proxy-Authorization must always be stripped: {from} -> {to}"
            );
            assert_eq!(
                request.headers().contains_key(AUTHORIZATION),
                keep_auth,
                "Authorization handling mismatch: {from} -> {to}"
            );
        }
    }
}
