use crate::audio;
use crate::state::{BgStyle, HeadMode, Hub, Lang, Skin};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Response, Server, StatusCode};

mod embedded { include!(concat!(env!("OUT_DIR"), "/embedded.rs")); }
pub fn embedded_count() -> usize { embedded::FILES.len() }
pub fn embedded_file(path: &str) -> Option<&'static [u8]> {
    embedded::FILES.iter().find(|(name, _)| *name == path).map(|(_, bytes)| *bytes)
}

#[derive(Debug, Default, PartialEq)]
pub struct SettingsQuery {
    pub bg_white: Option<bool>,
    pub bg_style: Option<BgStyle>,
    pub head_mode: Option<HeadMode>,
    pub audio_device: Option<String>,
    pub idle_strength: Option<f64>,
    pub music_strength: Option<f64>,
    pub skin: Option<Skin>,
    pub lang: Option<Lang>,
}

fn parse_strength(value: &str) -> Option<f64> {
    let parsed = value.parse::<f64>().ok()?;
    if parsed.is_finite() && (0.0..=3.0).contains(&parsed) { Some(parsed) } else { None }
}

fn url_decode(value: &str) -> Result<String, ()> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' => {
                if i + 2 >= bytes.len() { return Err(()); }
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).map_err(|_| ())?;
                out.push(u8::from_str_radix(hex, 16).map_err(|_| ())?);
                i += 3;
            }
            byte => { out.push(byte); i += 1; }
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

/// Parse supported settings from a raw query string.
/// Any unknown/invalid value for either key rejects the whole query.
pub fn parse_settings_query(query: &str) -> Result<SettingsQuery, ()> {
    let mut out = SettingsQuery::default();
    for pair in query.split('&') {
        if pair.is_empty() { continue; }
        let (key, raw_value) = match pair.split_once('=') { Some((key, value)) => (key, value), None => (pair, "") };
        let value = url_decode(raw_value)?;
        match key {
            "bgWhite" => {
                out.bg_white = Some(match value.to_ascii_lowercase().as_str() {
                    "1" | "true" => true,
                    "0" | "false" => false,
                    _ => return Err(()),
                });
            }
            "bgStyle" => {
                out.bg_style = Some(BgStyle::parse(&value).ok_or(())?);
            }
            "headMode" => {
                out.head_mode = Some(HeadMode::parse(&value).ok_or(())?);
            }
            "audioDevice" => {
                out.audio_device = Some(value);
            }
            "idleStrength" => {
                out.idle_strength = Some(parse_strength(&value).ok_or(())?);
            }
            "musicStrength" => {
                out.music_strength = Some(parse_strength(&value).ok_or(())?);
            }
            "skin" => {
                out.skin = Some(Skin::parse(&value).ok_or(())?);
            }
            "lang" => {
                out.lang = Some(Lang::parse(&value).ok_or(())?);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Parse the `bgWhite` parameter from a raw query string.
/// `Ok(None)` = parameter absent; `Ok(Some(v))` = 1/0/true/false; `Err(())` = invalid value.
pub fn parse_bg_white_query(query: &str) -> Result<Option<bool>, ()> {
    parse_settings_query(query).map(|settings| settings.bg_white)
}

/// root = Some(dir): serve files from disk (dev). None: serve the copy embedded in the exe.
pub fn start(port: u16, root: Option<PathBuf>, hub: Hub) -> io::Result<()> {
    let root = root.map(|r| r.canonicalize().unwrap_or(r));
    let server = Server::http(format!("127.0.0.1:{port}")).map_err(io::Error::other)?;
    thread::Builder::new().name("http-server".into()).spawn(move || {
        for request in server.incoming_requests() {
            let hub = hub.clone(); let root = root.clone();
            thread::spawn(move || { let path = request.url().split('?').next().unwrap_or("/").to_owned(); if request.method() == &Method::Get && path == "/events" {
                let (rx, snapshot) = hub.subscribe();
                let mut writer = request.into_writer();
                let result = (|| -> io::Result<()> {
                    writer.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: *\r\nTransfer-Encoding: chunked\r\n\r\n")?;
                    writer.flush()?;
                    write_sse_chunk(&mut writer, format!("data: {snapshot}\n\n").as_bytes())?;
                    loop {
                        match rx.recv_timeout(Duration::from_secs(15)) {
                            Ok(line) => write_sse_chunk(&mut writer, format!("data: {line}\n\n").as_bytes())?,
                            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => write_sse_chunk(&mut writer, b": ping\n\n")?,
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    writer.write_all(b"0\r\n\r\n")?;
                    writer.flush()
                })();
                if let Err(error) = result { crate::errln!("SSE client disconnected: {error}"); }
            } else if request.method() == &Method::Get && path == "/api/settings" {
                handle_settings(request, &hub);
            } else if request.method() == &Method::Get && path == "/api/audio/devices" {
                handle_audio_devices(request, &hub);
            } else { serve_file(request, root.as_deref()); } });
        }
    })?;
    Ok(())
}

fn process_settings_query(hub: &Hub, query: &str) -> (u16, String) {
    match parse_settings_query(query) {
        Ok(settings) => {
            if settings.bg_white.is_some() || settings.bg_style.is_some() || settings.head_mode.is_some() || settings.audio_device.is_some() || settings.idle_strength.is_some() || settings.music_strength.is_some() || settings.skin.is_some() {
                hub.set_all_settings(settings.bg_white, settings.bg_style, settings.head_mode, settings.audio_device, settings.idle_strength, settings.music_strength, settings.skin);
            }
            if let Some(lang) = settings.lang { hub.set_lang(lang); }
            (200, hub.settings_json_string())
        }
        Err(()) => (400, "{\"error\":\"invalid settings value\"}".to_owned()),
    }
}

fn handle_settings(request: tiny_http::Request, hub: &Hub) {
    let url = request.url().to_owned();
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
    let (status, body) = process_settings_query(hub, query);
    let headers = vec![
        Header::from_bytes("Content-Type", "application/json").unwrap(),
        Header::from_bytes("Access-Control-Allow-Origin", "*").unwrap(),
    ];
    let len = body.len();
    let _ = request.respond(Response::new(StatusCode(status), headers, body.as_bytes(), Some(len), None));
}

fn handle_audio_devices(request: tiny_http::Request, hub: &Hub) {
    let body = serde_json::json!({"devices": audio::list_output_devices(), "inputs": audio::list_input_devices(), "active": hub.active_audio_device(), "activeKind": hub.active_audio_kind()}).to_string();
    let headers = vec![
        Header::from_bytes("Content-Type", "application/json").unwrap(),
        Header::from_bytes("Access-Control-Allow-Origin", "*").unwrap(),
    ];
    let len = body.len();
    let _ = request.respond(Response::new(StatusCode(200), headers, body.as_bytes(), Some(len), None));
}

fn write_sse_chunk(writer: &mut (impl Write + ?Sized), frame: &[u8]) -> io::Result<()> {
    write!(writer, "{:X}\r\n", frame.len())?;
    writer.write_all(frame)?;
    writer.write_all(b"\r\n")?;
    writer.flush()
}

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() { "html" => "text/html; charset=utf-8", "js" => "text/javascript; charset=utf-8", "css" => "text/css; charset=utf-8", "json" => "application/json", "png" => "image/png", "svg" => "image/svg+xml", _ => "application/octet-stream" }
}

fn serve_file(request: tiny_http::Request, root: Option<&Path>) {
    let path = request.url().split('?').next().unwrap_or("/");
    let relative = match path { "/overlay" | "/overlay/" => "web/overlay/index.html", "/monitor" | "/monitor/" | "/setup" | "/setup/" => "web/monitor/index.html", _ => path.trim_start_matches('/') };
    let candidate = Path::new(relative);
    if candidate.components().any(|c| !matches!(c, Component::Normal(_))) { let _ = request.respond(Response::empty(400)); return; }
    let bytes: Option<std::borrow::Cow<'static, [u8]>> = match root {
        Some(root) => match root.join(candidate).canonicalize() { Ok(p) if p.starts_with(root) => std::fs::read(&p).ok().map(Into::into), _ => None },
        None => embedded::FILES.iter().find(|(p, _)| *p == relative).map(|(_, b)| (*b).into()),
    };
    match bytes {
        Some(bytes) => { let h = Header::from_bytes("Content-Type", mime_for(relative)).unwrap(); let _ = request.respond(Response::new(StatusCode(200), vec![h], bytes.as_ref(), Some(bytes.len()), None)); }
        None => { let _ = request.respond(Response::empty(404)); }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_bg_white_query, parse_settings_query, process_settings_query};
    use crate::state::{BgStyle, HeadMode, Hub, Skin};

    #[test]
    fn bg_white_parses_truthy_and_falsy() {
        assert_eq!(parse_bg_white_query("bgWhite=1"), Ok(Some(true)));
        assert_eq!(parse_bg_white_query("bgWhite=true"), Ok(Some(true)));
        assert_eq!(parse_bg_white_query("bgWhite=TRUE"), Ok(Some(true)));
        assert_eq!(parse_bg_white_query("bgWhite=0"), Ok(Some(false)));
        assert_eq!(parse_bg_white_query("bgWhite=false"), Ok(Some(false)));
        assert_eq!(parse_bg_white_query("bgWhite=False"), Ok(Some(false)));
    }

    #[test]
    fn bg_white_parses_with_other_params() {
        assert_eq!(parse_bg_white_query("x=1&bgWhite=1&y=2"), Ok(Some(true)));
        assert_eq!(parse_bg_white_query("foo=bar"), Ok(None));
        assert_eq!(parse_bg_white_query(""), Ok(None));
    }

    #[test]
    fn bg_white_rejects_unknown_values() {
        assert_eq!(parse_bg_white_query("bgWhite=2"), Err(()));
        assert_eq!(parse_bg_white_query("bgWhite=yes"), Err(()));
        assert_eq!(parse_bg_white_query("bgWhite="), Err(()));
        assert_eq!(parse_bg_white_query("bgWhite"), Err(()));
        assert_eq!(parse_bg_white_query("bgWhite=on"), Err(()));
    }

    #[test]
    fn settings_query_parses_bg_style() {
        assert_eq!(parse_settings_query("bgStyle=card").unwrap().bg_style, Some(BgStyle::Card));
        assert_eq!(parse_settings_query("bgStyle=sticker").unwrap().bg_style, Some(BgStyle::Sticker));
        assert_eq!(parse_settings_query("x=1&bgStyle=card&y=2").unwrap().bg_style, Some(BgStyle::Card));
        assert_eq!(parse_settings_query("bgStyle=xx"), Err(()));
        assert_eq!(parse_settings_query("bgStyle="), Err(()));
        assert_eq!(parse_settings_query("bgStyle"), Err(()));
    }

    #[test]
    fn settings_query_parses_combined_keys() {
        let value = parse_settings_query("bgWhite=1&bgStyle=card").unwrap();
        assert_eq!((value.bg_white, value.bg_style), (Some(true), Some(BgStyle::Card)));
        let value = parse_settings_query("bgStyle=sticker&bgWhite=false").unwrap();
        assert_eq!((value.bg_white, value.bg_style), (Some(false), Some(BgStyle::Sticker)));
        let value = parse_settings_query("bgWhite=true&bgStyle=card").unwrap();
        assert_eq!((value.bg_white, value.bg_style), (Some(true), Some(BgStyle::Card)));
    }

    #[test]
    fn settings_query_rejects_invalid_any_key() {
        assert_eq!(parse_settings_query("bgWhite=1&bgStyle=xx"), Err(()));
        assert_eq!(parse_settings_query("bgStyle=card&bgWhite=maybe"), Err(()));
        assert_eq!(parse_settings_query("bgWhite=1&bgStyle=card&bgStyle=xx"), Err(()));
    }

    #[test]
    fn process_settings_query_updates_combined_settings() {
        let hub = Hub::new();
        let (_rx, _snap) = hub.subscribe();
        let (status, body) = process_settings_query(&hub, "bgWhite=1&bgStyle=card");
        assert_eq!(status, 200);
        assert_eq!(body, "{\"bgWhite\":true,\"bgStyle\":\"card\",\"headMode\":\"idle\",\"audioDevice\":\"\",\"idleStrength\":1.0,\"musicStrength\":1.0,\"skin\":\"default\",\"lang\":\"en\"}");
        assert_eq!(hub.bg_white(), true);
        assert_eq!(hub.bg_style(), BgStyle::Card);
    }

    #[test]
    fn head_and_audio_settings_parse_and_update() {
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();
        let query = "headMode=music&audioDevice=Speakers%20%28DDJ-FLX4%29";
        let parsed = parse_settings_query(query).unwrap();
        assert_eq!(parsed.head_mode, Some(HeadMode::Music));
        assert_eq!(parsed.audio_device.as_deref(), Some("Speakers (DDJ-FLX4)"));
        let (status, body) = process_settings_query(&hub, query);
        assert_eq!(status, 200);
        assert!(body.contains("\"headMode\":\"music\""));
        assert!(body.contains("\"audioDevice\":\"Speakers (DDJ-FLX4)\""));
        assert!(rx.try_recv().unwrap().contains("\"audioDevice\":\"Speakers (DDJ-FLX4)\""));
        assert_eq!(parse_settings_query("headMode=loud"), Err(()));
        assert_eq!(parse_settings_query("audioDevice=bad%ZZ"), Err(()));
    }

    #[test]
    fn strength_settings_parse_and_update_together() {
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();
        let query = "headMode=music&idleStrength=0&musicStrength=1.75";
        let parsed = parse_settings_query(query).unwrap();
        assert_eq!(parsed.idle_strength, Some(0.0));
        assert_eq!(parsed.music_strength, Some(1.75));
        let (status, body) = process_settings_query(&hub, query);
        assert_eq!(status, 200);
        assert_eq!(hub.strengths(), (0.0, 1.75));
        assert!(body.contains("\"idleStrength\":0.0"));
        assert!(body.contains("\"musicStrength\":1.75"));
        let event = rx.try_recv().unwrap();
        assert!(event.contains("\"idleStrength\":0.0"));
        assert!(event.contains("\"musicStrength\":1.75"));
    }

    #[test]
    fn invalid_strength_is_rejected_atomically() {
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();
        for query in [
            "idleStrength=", "idleStrength=cat", "idleStrength=-0.01",
            "idleStrength=3.01", "idleStrength=NaN", "musicStrength=inf",
            "idleStrength=1&musicStrength=4", "idleStrength=0&musicStrength=nope",
        ] {
            assert_eq!(parse_settings_query(query), Err(()), "{query}");
            let (status, _) = process_settings_query(&hub, query);
            assert_eq!(status, 400, "{query}");
            assert_eq!(hub.strengths(), (1.0, 1.0), "{query}");
            assert!(rx.try_recv().is_err(), "invalid query emitted event: {query}");
        }
    }

    #[test]
    fn invalid_settings_query_keeps_state_and_emits_no_event() {
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();

        let (status, body) = process_settings_query(&hub, "bgWhite=1&bgStyle=card");
        assert_eq!(status, 200);
        assert!(body.starts_with("{\"bgWhite\":true,\"bgStyle\":\"card\""));
        let _ = rx.try_recv().expect("event from valid update");

        let (status, _body) = process_settings_query(&hub, "bgWhite=0&bgStyle=xx");
        assert_eq!(status, 400);
        assert_eq!(hub.bg_white(), true);
        assert_eq!(hub.bg_style(), BgStyle::Card);
        assert_eq!(hub.settings_json_string(), "{\"bgWhite\":true,\"bgStyle\":\"card\",\"headMode\":\"idle\",\"audioDevice\":\"\",\"idleStrength\":1.0,\"musicStrength\":1.0,\"skin\":\"default\",\"lang\":\"en\"}");
        assert!(rx.try_recv().is_err(), "invalid query must not emit settings event");

        let (status, _body) = process_settings_query(&hub, "bgWhite=nope&bgStyle=card");
        assert_eq!(status, 400);
        assert_eq!(hub.bg_white(), true);
        assert_eq!(hub.bg_style(), BgStyle::Card);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn lang_setting_parses_updates_and_rejects() {
        let hub = Hub::new();
        assert!(process_settings_query(&hub, "lang=vi").1.contains("\"lang\":\"vi\""));
        for bad in ["lang=", "lang=fr", "lang=EN"] {
            assert_eq!(process_settings_query(&hub, bad).0, 400, "{bad}");
        }
        assert_eq!(hub.lang().as_str(), "vi");
    }

    #[test]
    fn skin_settings_parse_update_and_reject_atomically() {
        assert_eq!(parse_settings_query("skin=default").unwrap().skin, Some(Skin::Default));
        assert_eq!(parse_settings_query("skin=miku").unwrap().skin, Some(Skin::Miku));
        assert_eq!(parse_settings_query("skin=hutao").unwrap().skin, Some(Skin::Hutao));
        assert_eq!(parse_settings_query("skin=cheems").unwrap().skin, Some(Skin::Cheems));
        for bad in ["skin=", "skin", "skin=cat", "skin=Miku", "skin=default%20"] {
            assert_eq!(parse_settings_query(bad), Err(()), "{bad}");
        }
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();
        let (status, body) = process_settings_query(&hub, "skin=hutao");
        assert_eq!(status, 200);
        assert!(body.ends_with("\"skin\":\"hutao\",\"lang\":\"en\"}"));
        assert_eq!(hub.skin(), Skin::Hutao);
        let event = rx.try_recv().unwrap();
        assert!(event.contains("\"type\":\"settings\""));
        assert!(event.contains("\"skin\":\"hutao\""));
        let (status, _) = process_settings_query(&hub, "skin=cheems&bgWhite=maybe");
        assert_eq!(status, 400);
        assert_eq!(hub.skin(), Skin::Hutao);
        assert_eq!(hub.bg_white(), false);
        assert!(rx.try_recv().is_err());
        let (status, _) = process_settings_query(&hub, "bgWhite=1&skin=nope");
        assert_eq!(status, 400);
        assert_eq!(hub.skin(), Skin::Hutao);
        assert_eq!(hub.bg_white(), false);
        assert!(rx.try_recv().is_err());
    }
}
