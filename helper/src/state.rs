use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BgStyle {
    Card,
    Sticker,
}

impl BgStyle {
    pub const DEFAULT: BgStyle = BgStyle::Sticker;

    pub fn as_str(self) -> &'static str {
        match self {
            BgStyle::Card => "card",
            BgStyle::Sticker => "sticker",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "card" => Some(BgStyle::Card),
            "sticker" => Some(BgStyle::Sticker),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadMode {
    Off,
    Idle,
    Music,
}

impl HeadMode {
    pub const DEFAULT: HeadMode = HeadMode::Idle;

    pub fn as_str(self) -> &'static str {
        match self {
            HeadMode::Off => "off",
            HeadMode::Idle => "idle",
            HeadMode::Music => "music",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "off" => Some(HeadMode::Off),
            "idle" => Some(HeadMode::Idle),
            "music" => Some(HeadMode::Music),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Skin {
    Default,
    Miku,
    Hutao,
    Cheems,
}

impl Skin {
    pub const DEFAULT: Skin = Skin::Default;

    pub fn as_str(self) -> &'static str {
        match self {
            Skin::Default => "default",
            Skin::Miku => "miku",
            Skin::Hutao => "hutao",
            Skin::Cheems => "cheems",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "default" => Some(Skin::Default),
            "miku" => Some(Skin::Miku),
            "hutao" => Some(Skin::Hutao),
            "cheems" => Some(Skin::Cheems),
            _ => None,
        }
    }
}

/// Language of the app window and the /setup page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Vi,
}

impl Lang {
    pub const DEFAULT: Lang = Lang::En;

    pub fn as_str(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Vi => "vi",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "en" => Some(Lang::En),
            "vi" => Some(Lang::Vi),
            _ => None,
        }
    }

    /// Pick the text for this language.
    pub fn tr(self, en: &'static str, vi: &'static str) -> &'static str {
        match self {
            Lang::En => en,
            Lang::Vi => vi,
        }
    }
}

#[derive(Serialize)]
struct SettingsPayload<'a> {
    #[serde(rename = "bgWhite")]
    bg_white: bool,
    #[serde(rename = "bgStyle")]
    bg_style: &'a str,
    #[serde(rename = "headMode")]
    head_mode: &'a str,
    #[serde(rename = "audioDevice")]
    audio_device: &'a str,
    #[serde(rename = "idleStrength")]
    idle_strength: f64,
    #[serde(rename = "musicStrength")]
    music_strength: f64,
    skin: &'a str,
    lang: &'a str,
}

#[derive(Serialize)]
struct SettingsEvent<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(rename = "bgWhite")]
    bg_white: bool,
    #[serde(rename = "bgStyle")]
    bg_style: &'a str,
    #[serde(rename = "headMode")]
    head_mode: &'a str,
    #[serde(rename = "audioDevice")]
    audio_device: &'a str,
    #[serde(rename = "idleStrength")]
    idle_strength: f64,
    #[serde(rename = "musicStrength")]
    music_strength: f64,
    skin: &'a str,
    lang: &'a str,
}

#[derive(Serialize)]
struct AudioPayload {
    active: bool,
    device: Option<String>,
    bpm: Option<f64>,
}

#[derive(Serialize)]
struct SnapshotPayload<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    t: f64,
    controls: &'a HashMap<String, f64>,
    settings: SettingsPayload<'a>,
    audio: AudioPayload,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStatus {
    pub active: bool,
    pub device: Option<String>,
    pub kind: Option<String>,
    pub level: f32,
    pub bpm: Option<f64>,
    pub silent: bool,
}

#[derive(Clone)]
pub struct Hub { inner: Arc<Mutex<Inner>> }
struct Inner {
    controls: HashMap<String, f64>,
    clients: Vec<mpsc::Sender<String>>,
    started: Instant,
    bg_white: bool,
    bg_style: BgStyle,
    head_mode: HeadMode,
    audio_device: String,
    idle_strength: f64,
    music_strength: f64,
    skin: Skin,
    lang: Lang,
    audio_active: bool,
    active_audio_name: Option<String>,
    active_audio_kind: Option<String>,
    audio_bpm: Option<f64>,
    audio_level: f32,
    audio_silent: bool,
    midi_connected: bool,
    midi_name: Option<String>,
}
impl Inner {
    fn broadcast_settings(&mut self) {
        let line = serde_json::to_string(&SettingsEvent {
            kind: "settings", bg_white: self.bg_white, bg_style: self.bg_style.as_str(),
            head_mode: self.head_mode.as_str(), audio_device: &self.audio_device,
            idle_strength: self.idle_strength, music_strength: self.music_strength,
            skin: self.skin.as_str(), lang: self.lang.as_str(),
        }).unwrap_or_default();
        self.clients.retain(|client| client.send(line.clone()).is_ok());
    }
}
impl Hub {
    pub fn new() -> Self { Self::with_settings(false, BgStyle::DEFAULT) }
    pub fn with_settings(bg_white: bool, bg_style: BgStyle) -> Self {
        Self::with_all_settings(bg_white, bg_style, HeadMode::DEFAULT, String::new(), 1.0, 1.0, Skin::DEFAULT)
    }
    pub fn with_all_settings(bg_white: bool, bg_style: BgStyle, head_mode: HeadMode, audio_device: String, idle_strength: f64, music_strength: f64, skin: Skin) -> Self {
        Self { inner: Arc::new(Mutex::new(Inner {
            controls: HashMap::new(), clients: Vec::new(), started: Instant::now(),
            bg_white, bg_style, head_mode, audio_device, idle_strength, music_strength, skin,
            lang: Lang::DEFAULT, audio_active: false, active_audio_name: None, active_audio_kind: None, audio_bpm: None,
            audio_level: 0.0, audio_silent: false, midi_connected: false, midi_name: None,
        })) }
    }
    pub fn bg_white(&self) -> bool {
        self.inner.lock().map(|inner| inner.bg_white).unwrap_or(false)
    }
    pub fn bg_style(&self) -> BgStyle {
        self.inner.lock().map(|inner| inner.bg_style).unwrap_or(BgStyle::DEFAULT)
    }
    pub fn head_mode(&self) -> HeadMode {
        self.inner.lock().map(|inner| inner.head_mode).unwrap_or(HeadMode::DEFAULT)
    }
    pub fn audio_device(&self) -> String {
        self.inner.lock().map(|inner| inner.audio_device.clone()).unwrap_or_default()
    }
    pub fn strengths(&self) -> (f64, f64) {
        self.inner.lock().map(|inner| (inner.idle_strength, inner.music_strength)).unwrap_or((1.0, 1.0))
    }
    pub fn skin(&self) -> Skin {
        self.inner.lock().map(|inner| inner.skin).unwrap_or(Skin::DEFAULT)
    }
    pub fn lang(&self) -> Lang {
        self.inner.lock().map(|inner| inner.lang).unwrap_or(Lang::DEFAULT)
    }
    pub fn active_audio_device(&self) -> Option<String> {
        self.inner.lock().ok().and_then(|inner| inner.active_audio_name.clone())
    }
    pub fn active_audio_kind(&self) -> Option<String> {
        self.inner.lock().ok().and_then(|inner| inner.active_audio_kind.clone())
    }
    /// Quick status for the native GUI; safe to call at any time and stays
    /// correct even when events were published before the GUI subscribed.
    pub fn audio_status(&self) -> AudioStatus {
        match self.inner.lock() {
            Ok(inner) => AudioStatus {
                active: inner.audio_active,
                device: inner.active_audio_name.clone(),
                kind: inner.active_audio_kind.clone(),
                level: inner.audio_level,
                bpm: inner.audio_bpm,
                silent: inner.audio_silent,
            },
            Err(_) => AudioStatus::default(),
        }
    }
    pub fn midi_status(&self) -> (bool, Option<String>) {
        self.inner
            .lock()
            .map(|inner| (inner.midi_connected, inner.midi_name.clone()))
            .unwrap_or((false, None))
    }
    pub fn settings_json(&self) -> Value {
        if let Ok(inner) = self.inner.lock() {
            json!({"bgWhite": inner.bg_white, "bgStyle": inner.bg_style.as_str(), "headMode": inner.head_mode.as_str(), "audioDevice": inner.audio_device, "idleStrength": inner.idle_strength, "musicStrength": inner.music_strength, "skin": inner.skin.as_str(), "lang": inner.lang.as_str()})
        } else {
            json!({"bgWhite": false, "bgStyle": BgStyle::DEFAULT.as_str(), "headMode": HeadMode::DEFAULT.as_str(), "audioDevice": "", "idleStrength": 1.0, "musicStrength": 1.0, "skin": Skin::DEFAULT.as_str(), "lang": Lang::DEFAULT.as_str()})
        }
    }
    /// Serialized in contract field order so HTTP output is deterministic.
    pub fn settings_json_string(&self) -> String {
        if let Ok(inner) = self.inner.lock() {
            let payload = SettingsPayload {
                bg_white: inner.bg_white, bg_style: inner.bg_style.as_str(),
                head_mode: inner.head_mode.as_str(), audio_device: &inner.audio_device,
                idle_strength: inner.idle_strength, music_strength: inner.music_strength,
                skin: inner.skin.as_str(), lang: inner.lang.as_str(),
            };
            serde_json::to_string(&payload).unwrap_or_else(|_| fallback_settings_json())
        } else {
            fallback_settings_json()
        }
    }
    pub fn publish_value(&self, value: Value) {
        let line = value.to_string();
        if let Ok(mut inner) = self.inner.lock() {
            match value["type"].as_str().unwrap_or("") {
                "ev" => {
                    let kind = value["kind"].as_str().unwrap_or("");
                    if kind == "abs" || kind == "btn" || kind == "touch" {
                        if let (Some(id), Some(v)) = (value["id"].as_str(), value["v"].as_f64()) {
                            inner.controls.insert(id.to_owned(), v);
                        }
                    }
                }
                "audio" => {
                    if let Some(active) = value["active"].as_bool() { inner.audio_active = active; }
                    if let Some(device) = value["device"].as_str() { inner.active_audio_name = Some(device.to_owned()); }
                    else if value.get("device").is_some_and(Value::is_null) { inner.active_audio_name = None; }
                    if let Some(kind) = value["kind"].as_str() { inner.active_audio_kind = Some(kind.to_owned()); }
                    else if value.get("kind").is_some_and(Value::is_null) { inner.active_audio_kind = None; }
                    if let Some(bpm) = value["bpm"].as_f64() { inner.audio_bpm = Some(bpm); }
                    else if value.get("bpm").is_some_and(Value::is_null) { inner.audio_bpm = None; }
                    if let Some(level) = value["level"].as_f64() { inner.audio_level = (level as f32).clamp(0.0, 1.0); }
                    if let Some(silent) = value["silent"].as_bool() { inner.audio_silent = silent; }
                }
                "beat" => {
                    if let Some(bpm) = value["bpm"].as_f64() { inner.audio_bpm = Some(bpm); }
                }
                "device" => {
                    inner.midi_connected = value["connected"].as_bool().unwrap_or(false);
                    if let Some(name) = value["name"].as_str() {
                        inner.midi_name = Some(name.to_owned());
                    } else if value.get("name").is_some_and(Value::is_null) {
                        inner.midi_name = None;
                    }
                }
                _ => {}
            }
            inner.clients.retain(|client| client.send(line.clone()).is_ok());
        }
    }
    /// Update any settings and broadcast one `settings` event to every SSE client.
    /// Bypasses the recorder on purpose: settings are not written to --record.
    pub fn set_all_settings(&self, bg_white: Option<bool>, bg_style: Option<BgStyle>, head_mode: Option<HeadMode>, audio_device: Option<String>, idle_strength: Option<f64>, music_strength: Option<f64>, skin: Option<Skin>) {
        if bg_white.is_none() && bg_style.is_none() && head_mode.is_none() && audio_device.is_none() && idle_strength.is_none() && music_strength.is_none() && skin.is_none() { return; }
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(value) = bg_white { inner.bg_white = value; }
            if let Some(style) = bg_style { inner.bg_style = style; }
            if let Some(mode) = head_mode { inner.head_mode = mode; }
            if let Some(device) = audio_device { inner.audio_device = device; }
            if let Some(value) = idle_strength { inner.idle_strength = value; }
            if let Some(value) = music_strength { inner.music_strength = value; }
            if let Some(value) = skin { inner.skin = value; }
            inner.broadcast_settings();
        }
    }
    pub fn set_lang(&self, lang: Lang) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.lang = lang;
            inner.broadcast_settings();
        }
    }
    pub fn set_settings(&self, bg_white: Option<bool>, bg_style: Option<BgStyle>) {
        self.set_all_settings(bg_white, bg_style, None, None, None, None, None);
    }
    pub fn set_bg_white(&self, bg_white: bool) { self.set_settings(Some(bg_white), None); }
    pub fn set_bg_style(&self, bg_style: BgStyle) { self.set_settings(None, Some(bg_style)); }
    pub fn subscribe(&self) -> (mpsc::Receiver<String>, String) {
        let (tx, rx) = mpsc::channel();
        let snapshot = if let Ok(mut inner) = self.inner.lock() {
            inner.clients.push(tx);
            let payload = SnapshotPayload {
                kind: "snapshot",
                t: inner.started.elapsed().as_secs_f64() * 1000.0,
                controls: &inner.controls,
                settings: SettingsPayload {
                    bg_white: inner.bg_white, bg_style: inner.bg_style.as_str(),
                    head_mode: inner.head_mode.as_str(), audio_device: &inner.audio_device,
                    idle_strength: inner.idle_strength, music_strength: inner.music_strength,
                    skin: inner.skin.as_str(), lang: inner.lang.as_str(),
                },
                audio: AudioPayload {
                    active: inner.audio_active,
                    device: inner.active_audio_name.clone(),
                    bpm: inner.audio_bpm,
                },
            };
            serde_json::to_string(&payload).unwrap_or_else(|_| fallback_snapshot())
        } else { fallback_snapshot() };
        (rx, snapshot)
    }
}

fn fallback_settings_json() -> String {
    "{\"bgWhite\":false,\"bgStyle\":\"sticker\",\"headMode\":\"idle\",\"audioDevice\":\"\",\"idleStrength\":1.0,\"musicStrength\":1.0,\"skin\":\"default\",\"lang\":\"en\"}".to_owned()
}

fn fallback_snapshot() -> String {
    let controls = HashMap::new();
    let payload = SnapshotPayload {
        kind: "snapshot", t: 0.0, controls: &controls,
        settings: SettingsPayload { bg_white: false, bg_style: BgStyle::DEFAULT.as_str(), head_mode: HeadMode::DEFAULT.as_str(), audio_device: "", idle_strength: 1.0, music_strength: 1.0, skin: Skin::DEFAULT.as_str(), lang: Lang::DEFAULT.as_str() },
        audio: AudioPayload { active: false, device: None, bpm: None },
    };
    serde_json::to_string(&payload).unwrap_or_else(|_| {
        "{\"type\":\"snapshot\",\"t\":0,\"controls\":{},\"settings\":{\"bgWhite\":false,\"bgStyle\":\"sticker\",\"headMode\":\"idle\",\"audioDevice\":\"\",\"idleStrength\":1.0,\"musicStrength\":1.0,\"skin\":\"default\",\"lang\":\"en\"},\"audio\":{\"active\":false,\"device\":null,\"bpm\":null}}".to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::{BgStyle, HeadMode, Hub, Lang, Skin};
    use serde_json::Value;

    fn parse(s: &str) -> Value { serde_json::from_str(s).unwrap() }

    #[test]
    fn snapshot_includes_settings_and_audio_defaults() {
        let hub = Hub::new();
        let (_rx, snapshot) = hub.subscribe();
        let value = parse(&snapshot);
        assert_eq!(value["type"], "snapshot");
        assert_eq!(value["settings"], parse("{\"bgWhite\":false,\"bgStyle\":\"sticker\",\"headMode\":\"idle\",\"audioDevice\":\"\",\"idleStrength\":1.0,\"musicStrength\":1.0,\"skin\":\"default\",\"lang\":\"en\"}"));
        assert_eq!(value["audio"], parse("{\"active\":false,\"device\":null,\"bpm\":null}"));
    }

    #[test]
    fn snapshot_includes_settings_flag_values() {
        let hub = Hub::with_all_settings(true, BgStyle::Card, HeadMode::Music, "FLX4".into(), 0.65, 1.8, Skin::Miku);
        let (_rx, snapshot) = hub.subscribe();
        let value = parse(&snapshot);
        assert_eq!(value["settings"]["bgWhite"], true);
        assert_eq!(value["settings"]["bgStyle"], "card");
        assert_eq!(value["settings"]["headMode"], "music");
        assert_eq!(value["settings"]["audioDevice"], "FLX4");
        assert_eq!(value["settings"]["idleStrength"], 0.65);
        assert_eq!(value["settings"]["musicStrength"], 1.8);
        assert_eq!(value["settings"]["skin"], "miku");
    }

    #[test]
    fn set_bg_white_broadcasts_settings_with_style_to_all_clients() {
        let hub = Hub::new();
        let (rx1, snap1) = hub.subscribe();
        let (rx2, snap2) = hub.subscribe();
        assert_eq!(parse(&snap1)["settings"]["bgWhite"], false);
        assert_eq!(parse(&snap2)["settings"]["bgStyle"], "sticker");

        hub.set_bg_white(true);
        assert_eq!(hub.bg_white(), true);
        assert_eq!(hub.bg_style(), BgStyle::Sticker);
        assert_eq!(hub.settings_json(), parse("{\"bgWhite\":true,\"bgStyle\":\"sticker\",\"headMode\":\"idle\",\"audioDevice\":\"\",\"idleStrength\":1.0,\"musicStrength\":1.0,\"skin\":\"default\",\"lang\":\"en\"}"));
        assert_eq!(hub.settings_json_string(), "{\"bgWhite\":true,\"bgStyle\":\"sticker\",\"headMode\":\"idle\",\"audioDevice\":\"\",\"idleStrength\":1.0,\"musicStrength\":1.0,\"skin\":\"default\",\"lang\":\"en\"}");
        for rx in [rx1, rx2] {
            let event = parse(&rx.try_recv().expect("settings event"));
            assert_eq!(event["type"], "settings");
            assert_eq!(event["bgWhite"], true);
            assert_eq!(event["bgStyle"], "sticker");
            assert_eq!(event["headMode"], "idle");
            assert_eq!(event["audioDevice"], "");
            assert_eq!(event["idleStrength"], 1.0);
            assert_eq!(event["musicStrength"], 1.0);
            assert_eq!(event["skin"], "default");
        }
    }

    #[test]
    fn set_settings_updates_fields_and_emits_one_event() {
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();
        hub.set_all_settings(Some(true), Some(BgStyle::Card), Some(HeadMode::Music), Some("Speakers".into()), Some(0.5), Some(1.75), Some(Skin::Cheems));
        let event = parse(&rx.try_recv().expect("settings event"));
        assert_eq!(event["bgWhite"], true);
        assert_eq!(event["bgStyle"], "card");
        assert_eq!(event["headMode"], "music");
        assert_eq!(event["audioDevice"], "Speakers");
        assert_eq!(event["idleStrength"], 0.5);
        assert_eq!(event["musicStrength"], 1.75);
        assert_eq!(event["skin"], "cheems");
        assert_eq!(hub.skin(), Skin::Cheems);
        assert!(rx.try_recv().is_err());
        hub.set_settings(None, Some(BgStyle::Sticker));
        let event = parse(&rx.try_recv().expect("settings event"));
        assert_eq!(event["headMode"], "music");
        assert_eq!(event["audioDevice"], "Speakers");
        assert_eq!(hub.head_mode(), HeadMode::Music);
        assert_eq!(hub.audio_device(), "Speakers");
    }

    #[test]
    fn language_defaults_to_english_and_is_broadcast() {
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();
        assert_eq!(hub.lang(), Lang::En);
        hub.set_lang(Lang::Vi);
        assert_eq!(parse(&rx.try_recv().unwrap())["lang"], "vi");
        assert_eq!(hub.settings_json()["lang"], "vi");
        assert_eq!(parse(&hub.subscribe().1)["settings"]["lang"], "vi");
    }

    #[test]
    fn quick_status_tracks_audio_and_midi_before_gui_subscribes() {
        let hub = Hub::new();
        hub.publish_value(parse(r#"{"type":"device","connected":true,"name":"DDJ-FLX4"}"#));
        hub.publish_value(parse(r#"{"type":"audio","active":true,"device":"Speakers (DDJ-FLX4)","kind":"loopback","level":0.42,"bpm":124.0,"silent":false}"#));
        assert_eq!(hub.midi_status(), (true, Some("DDJ-FLX4".to_owned())));
        let audio = hub.audio_status();
        assert!(audio.active);
        assert_eq!(audio.device.as_deref(), Some("Speakers (DDJ-FLX4)"));
        assert_eq!(audio.kind.as_deref(), Some("loopback"));
        assert!((audio.level - 0.42).abs() < 1e-6);
        assert_eq!(audio.bpm, Some(124.0));
        assert!(!audio.silent);
        hub.publish_value(parse(r#"{"type":"audio","active":false,"device":null,"kind":null,"level":0.0,"bpm":null,"silent":true}"#));
        let audio = hub.audio_status();
        assert!(!audio.active);
        assert_eq!(audio.device, None);
        assert_eq!(audio.kind, None);
        assert!(audio.silent);
        hub.publish_value(parse(r#"{"type":"device","connected":false,"name":"DDJ-FLX4"}"#));
        assert_eq!(hub.midi_status(), (false, Some("DDJ-FLX4".to_owned())));
    }

    #[test]
    fn audio_and_beat_update_snapshot_without_becoming_controls() {
        let hub = Hub::new();
        let (rx, _snap) = hub.subscribe();
        hub.publish_value(parse("{\"type\":\"audio\",\"active\":true,\"device\":\"Speakers\",\"level\":0.2}"));
        hub.publish_value(parse("{\"type\":\"beat\",\"bpm\":124.0,\"conf\":0.8,\"phase\":0}"));
        let _ = rx.try_recv().unwrap();
        let _ = rx.try_recv().unwrap();
        let (_rx2, snapshot) = hub.subscribe();
        let value = parse(&snapshot);
        assert_eq!(value["audio"]["active"], true);
        assert_eq!(value["audio"]["device"], "Speakers");
        assert_eq!(value["audio"]["bpm"], 124.0);
        assert_eq!(value["controls"], parse("{}"));
    }
}
