use crate::*;
use axum::{
    extract::Request,
    http::{HeaderMap, Method, Uri, header::*, uri::Authority},
    middleware::Next,
};
use regex::Regex;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    net::IpAddr,
    str::FromStr,
    sync::LazyLock,
};

fn accepts(host: &str, origin: Option<&str>, allowed: &[String]) -> bool {
    let Ok(authority) = Authority::from_str(host) else {
        return false;
    };
    if host.contains('@') || (host != authority.host() && authority.port_u16().is_none()) {
        return false;
    }
    let name = authority.host();
    if !(name.eq_ignore_ascii_case("localhost")
        || name.trim_matches(['[', ']']).parse::<IpAddr>().is_ok()
        || allowed.iter().any(|a| name.eq_ignore_ascii_case(a)))
    {
        return false;
    }
    if let Some(origin) = origin {
        let Ok(uri) = Uri::from_str(origin) else {
            return false;
        };
        return matches!(uri.scheme_str(), Some("http" | "https"))
            && uri
                .authority()
                .is_some_and(|a| a.as_str().eq_ignore_ascii_case(host))
            && uri.path() == "/"
            && uri.query().is_none();
    }
    true
}
pub async fn guard(State(app): State<Shared>, req: Request, next: Next) -> Response {
    let h = req.headers();
    let host = h
        .get(HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let write = !matches!(*req.method(), Method::GET | Method::HEAD);
    let origin = if write || req.uri().path() == "/ws" {
        h.get(ORIGIN).map(|v| v.to_str().unwrap_or_default())
    } else {
        None
    };
    let mut res = if h.get_all(HOST).iter().count() != 1
        || h.get_all(ORIGIN).iter().count() > 1
        || !accepts(host, origin, &app.config.allowed_hosts)
    {
        (StatusCode::FORBIDDEN, "This host or origin is not allowed.").into_response()
    } else if matches!(*req.method(), Method::POST | Method::PATCH | Method::PUT)
        && !h
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| {
                v.split(';')
                    .next()
                    .unwrap()
                    .trim()
                    .eq_ignore_ascii_case("application/json")
            })
    {
        (StatusCode::UNSUPPORTED_MEDIA_TYPE, "Send application/json.").into_response()
    } else {
        next.run(req).await
    };
    let h = res.headers_mut();
    h.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.entry(CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static("default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"));
    h.entry(CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    res
}
pub async fn asset(State(app): State<Shared>, uri: Uri, h: HeaderMap) -> Response {
    let name = match uri.path() {
        "/" | "/index.html" => "index.html",
        s if s.starts_with("/c/") && !s[3..].contains('/') => "index.html",
        s => s.trim_start_matches('/'),
    };
    macro_rules! assets{($($file:literal),*)=>{match name{$($file=>include_bytes!(concat!("../web/",$file)).as_slice(),)*_=>return StatusCode::NOT_FOUND.into_response()}}}
    let embedded = assets!(
        "index.html",
        "favicon.svg",
        "style.css",
        "app.js",
        "icons.js",
        "render.js",
        "vendor/marked.js",
        "vendor/purify.js",
        "vendor/highlight.js"
    );
    let disk;
    let bytes = if let Some(dir) = &app.config.web_dir {
        let file = dir.join(name);
        if !file.canonicalize().is_ok_and(|p| p.starts_with(dir)) {
            return StatusCode::NOT_FOUND.into_response();
        }
        let Ok(b) = tokio::fs::read(file).await else {
            return StatusCode::NOT_FOUND.into_response();
        };
        disk = b;
        disk.as_slice()
    } else {
        embedded
    };
    let mut hash = DefaultHasher::new();
    bytes.hash(&mut hash);
    let etag = format!("\"{:x}\"", hash.finish());
    let mime = if name.ends_with(".js") {
        "text/javascript"
    } else if name.ends_with(".svg") {
        "image/svg+xml"
    } else if name.ends_with(".css") {
        "text/css"
    } else {
        "text/html; charset=utf-8"
    };
    let mut res = if h.get(IF_NONE_MATCH).is_some_and(|t| t == etag.as_str()) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        bytes.to_vec().into_response()
    };
    let headers = res.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(ETAG, etag.parse().unwrap());
    res
}
#[test]
fn hosts() {
    let allowed = vec!["huddle.internal".into()];
    for host in [
        "localhost:7878",
        "127.0.0.1:42",
        "[::1]:7878",
        "huddle.internal",
    ] {
        assert!(accepts(host, Some(&format!("http://{host}")), &allowed));
        assert!(accepts(host, None, &allowed));
        for origin in [
            "null",
            "http://example.org",
            "https://localhost:678",
            "http://localhost:7878@evil.com",
        ] {
            assert!(!accepts(host, Some(origin), &allowed));
        }
    }
    for s in [
        "localhost.evil",
        "x@localhost",
        "untrusted:7878",
        "localhost:invalid",
        "",
    ] {
        assert!(!accepts(s, None, &allowed));
    }
}

// A tool may echo a credential bearing Git URL even though discovery only
// publishes the sanitized site URL. Filter common credential forms before
// recording tool data, agent output, or the stderr tail.
static USER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)((?:https?|ssh)://)[^/\s]+@").unwrap());
static AUTH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)([?&](?:access_token|private_token|api_key|token)=|authorization:\s*(?:bearer|basic)\s+)[^\s&"'<>]+"#).unwrap()
});

pub fn check_input(text: &str) -> Result<()> {
    anyhow::ensure!(
        !AUTH.is_match(text)
            && !USER
                .find_iter(text)
                .any(|m| !m.as_str().eq_ignore_ascii_case("ssh://git@")),
        "Remove credentials from URLs, tokens and authorization headers before sharing this text."
    );
    Ok(())
}

// Keep a possible credential in memory until its value is complete. A timer
// can fire between any two characters, including inside the field name.
pub fn stream_end(text: &str) -> usize {
    static OPEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:(?:https?|ssh)://[^/\s]*|[?&]\S*|authorization:\s*(?:(?:bearer|basic)\s+)?\S*)\z").unwrap()
    });
    if let Some(m) = OPEN.find(text) {
        return m.start();
    }
    let bytes = text.as_bytes();
    let prefixes = ["https://", "http://", "ssh://", "authorization:"];
    for n in (1..=bytes.len().min("authorization:".len())).rev() {
        if prefixes.iter().any(|prefix| {
            prefix
                .as_bytes()
                .get(..n)
                .is_some_and(|start| bytes[bytes.len() - n..].eq_ignore_ascii_case(start))
        }) {
            return bytes.len() - n;
        }
    }
    bytes.len()
}

pub fn scrub(value: &mut Value) {
    match value {
        Value::Array(values) => values.iter_mut().for_each(scrub),
        Value::Object(map) => map.values_mut().for_each(scrub),
        Value::String(text) => {
            if text.contains('@') {
                *text = USER.replace_all(text, "$1").into_owned();
            }
            if AUTH.is_match(text) {
                *text = AUTH.replace_all(text, "${1}[redacted]").into_owned();
            }
        }
        _ => {}
    }
}

#[test]
fn filters_tool_credentials() {
    let mut v = json!({"input":["https://person:example@example.org/a/b?token=example"],"output":"Authorization: Bearer example"});
    scrub(&mut v);
    assert_eq!(v["input"][0], "https://example.org/a/b?token=[redacted]");
    assert_eq!(v["output"], "Authorization: Bearer [redacted]");
}

#[test]
fn credentials_split_across_timer_ticks() {
    for sample in [
        "Check https://user:example@example.org/a?token=example then continue.",
        "Try SSH://user:example@host/a or ?private_token=example&b=ok",
        "Header Authorization:  Bearer example and more text",
        "Header AUTHORIZATION:\tBasic example",
    ] {
        assert!(check_input(sample).is_err());
        let mut expected = json!(sample);
        scrub(&mut expected);
        let mut pending = String::new();
        let mut result = String::new();
        for c in sample.chars() {
            pending.push(c);
            let end = stream_end(&pending);
            let mut chunk = json!(pending.drain(..end).collect::<String>());
            scrub(&mut chunk);
            result.push_str(chunk.as_str().unwrap());
        }
        let mut tail = json!(pending);
        scrub(&mut tail);
        result.push_str(tail.as_str().unwrap());
        assert_eq!(expected, result);
    }
    assert!(check_input("Use ssh://git@github.com/org/repo").is_ok());
}
