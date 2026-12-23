use crate::state::{BgStyle, HeadMode, Hub, Lang, Skin};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The persisted settings, exactly the keys of `GET /api/settings`.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub bg_white: bool,
    pub bg_style: BgStyle,
    pub head_mode: HeadMode,
    pub audio_device: String,
    pub idle_strength: f64,
    pub music_strength: f64,
    pub skin: Skin,
    pub lang: Lang,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            bg_white: false,
            bg_style: BgStyle::DEFAULT,
            head_mode: HeadMode::DEFAULT,
            audio_device: String::new(),
            idle_strength: 1.0,
            music_strength: 1.0,
            skin: Skin::DEFAULT,
            lang: Lang::DEFAULT,
        }
    }
}

impl Settings {
    pub fn from_hub(hub: &Hub) -> Self {
        let (idle, music) = hub.strengths();
        Self {
            bg_white: hub.bg_white(),
            bg_style: hub.bg_style(),
            head_mode: hub.head_mode(),
            audio_device: hub.audio_device(),
            idle_strength: idle,
            music_strength: music,
            skin: hub.skin(),
            lang: hub.lang(),
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "bgWhite": self.bg_white,
            "bgStyle": self.bg_style.as_str(),
            "headMode": self.head_mode.as_str(),
            "audioDevice": self.audio_device,
            "idleStrength": self.idle_strength,
            "musicStrength": self.music_strength,
            "skin": self.skin.as_str(),
            "lang": self.lang.as_str(),
        })
    }

    #[cfg(test)]
    pub fn to_json_string(&self) -> String {
        self.to_json().to_string()
    }
}

fn valid_strength(value: Option<&Value>) -> Option<f64> {
    let number = value?.as_f64()?;
    (number.is_finite() && (0.0..=3.0).contains(&number)).then_some(number)
}

/// Parse a settings JSON value tolerantly: every missing or invalid key falls
/// back to its default without affecting the other keys.
pub fn parse_settings_value(value: &Value) -> Settings {
    let mut out = Settings::default();
    let Some(object) = value.as_object() else {
        return out;
    };
    if let Some(v) = object.get("bgWhite").and_then(Value::as_bool) {
        out.bg_white = v;
    }
    if let Some(v) = object.get("bgStyle").and_then(Value::as_str).and_then(BgStyle::parse) {
        out.bg_style = v;
    }
    if let Some(v) = object.get("headMode").and_then(Value::as_str).and_then(HeadMode::parse) {
        out.head_mode = v;
    }
    if let Some(v) = object.get("audioDevice").and_then(Value::as_str) {
        out.audio_device = v.to_owned();
    }
    if let Some(v) = valid_strength(object.get("idleStrength")) {
        out.idle_strength = v;
    }
    if let Some(v) = valid_strength(object.get("musicStrength")) {
        out.music_strength = v;
    }
    if let Some(v) = object.get("skin").and_then(Value::as_str).and_then(Skin::parse) {
        out.skin = v;
    }
    if let Some(v) = object.get("lang").and_then(Value::as_str).and_then(Lang::parse) {
        out.lang = v;
    }
    out
}

/// Read settings from disk. Missing, unreadable or corrupt files yield the
/// defaults (per key), never an error.
pub fn load(path: &Path) -> Settings {
    let Ok(bytes) = fs::read(path) else {
        return Settings::default();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return Settings::default();
    };
    parse_settings_value(&value)
}

/// Write settings to a temporary sibling file and rename it into place.
pub fn write_atomic(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp = temp_path(path);
    let body = serde_json::to_vec_pretty(&settings.to_json()).map_err(std::io::Error::other)?;
    fs::write(&tmp, body)?;
    fs::rename(&tmp, path)
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// `%APPDATA%\BongoDJ\settings.json`, with a local fallback if APPDATA is unset.
pub fn default_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.trim().is_empty() {
            return PathBuf::from(appdata).join("BongoDJ").join("settings.json");
        }
    }
    std::env::temp_dir().join("BongoDJ").join("settings.json")
}

/// Command-line settings overrides (`None` = flag not supplied).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CliOverrides {
    pub bg_white: Option<bool>,
    pub bg_style: Option<BgStyle>,
    pub head_mode: Option<HeadMode>,
    pub audio_device: Option<String>,
    pub idle_strength: Option<f64>,
    pub music_strength: Option<f64>,
    pub skin: Option<Skin>,
    pub lang: Option<Lang>,
}

/// Priority: defaults < file < command-line flags.
pub fn resolve(file: Settings, cli: &CliOverrides) -> Settings {
    let mut out = file;
    if let Some(value) = cli.bg_white {
        out.bg_white = value;
    }
    if let Some(value) = cli.bg_style {
        out.bg_style = value;
    }
    if let Some(value) = cli.head_mode {
        out.head_mode = value;
    }
    if let Some(value) = &cli.audio_device {
        out.audio_device = value.clone();
    }
    if let Some(value) = cli.idle_strength {
        out.idle_strength = value;
    }
    if let Some(value) = cli.music_strength {
        out.music_strength = value;
    }
    if let Some(value) = cli.skin {
        out.skin = value;
    }
    if let Some(value) = cli.lang {
        out.lang = value;
    }
    out
}

/// Debounced settings writer: persists 500 ms after the last change and
/// flushes on exit. Shared with the GUI so closing right after a click saves.
#[derive(Clone)]
pub struct Saver {
    inner: std::sync::Arc<std::sync::Mutex<SaverState>>,
}

struct SaverState {
    path: PathBuf,
    saved: Settings,
    pending: Option<Settings>,
    dirty_since: Option<std::time::Instant>,
}

impl Saver {
    pub fn new(path: PathBuf, initial: Settings) -> Self {
        Self {
            inner: std::sync::Arc::new(std::sync::Mutex::new(SaverState {
                path,
                saved: initial,
                pending: None,
                dirty_since: None,
            })),
        }
    }

    /// Record the latest settings; writing happens in `flush_if_due`.
    pub fn observe(&self, current: Settings, now: std::time::Instant) {
        if let Ok(mut state) = self.inner.lock() {
            if current == state.saved {
                state.pending = None;
                state.dirty_since = None;
                return;
            }
            if state.pending.as_ref() != Some(&current) {
                state.pending = Some(current);
                state.dirty_since = Some(now);
            }
        }
    }

    /// Write once the current value has been stable for 500 ms.
    pub fn flush_if_due(&self, now: std::time::Instant) {
        let to_write = {
            let Ok(mut state) = self.inner.lock() else { return };
            let Some(since) = state.dirty_since else { return };
            if now.duration_since(since) < std::time::Duration::from_millis(500) {
                return;
            }
            let Some(pending) = state.pending.clone() else { return };
            if pending == state.saved {
                state.pending = None;
                state.dirty_since = None;
                return;
            }
            (state.path.clone(), pending)
        };
        if write_atomic(&to_write.0, &to_write.1).is_ok() {
            if let Ok(mut state) = self.inner.lock() {
                state.saved = to_write.1;
                state.pending = None;
                state.dirty_since = None;
            }
        }
    }

    /// Immediate write of a pending change (used when the window closes).
    pub fn flush_now(&self) {
        let to_write = {
            let Ok(state) = self.inner.lock() else { return };
            let Some(pending) = state.pending.clone() else { return };
            if pending == state.saved {
                return;
            }
            (state.path.clone(), pending)
        };
        if write_atomic(&to_write.0, &to_write.1).is_ok() {
            if let Ok(mut state) = self.inner.lock() {
                state.saved = to_write.1;
                state.pending = None;
                state.dirty_since = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "bongodj_config_test_{}_{}_{}",
            name,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        dir.join("settings.json")
    }

    #[test]
    fn defaults_are_contract_defaults() {
        let s = Settings::default();
        assert!(!s.bg_white);
        assert_eq!(s.bg_style, BgStyle::Sticker);
        assert_eq!(s.head_mode, HeadMode::Idle);
        assert_eq!(s.audio_device, "");
        assert_eq!(s.idle_strength, 1.0);
        assert_eq!(s.music_strength, 1.0);
        assert_eq!(s.skin, Skin::Default);
        assert_eq!(
            s.to_json_string(),
            "{\"audioDevice\":\"\",\"bgStyle\":\"sticker\",\"bgWhite\":false,\"headMode\":\"idle\",\"idleStrength\":1.0,\"lang\":\"en\",\"musicStrength\":1.0,\"skin\":\"default\"}"
        );
    }

    #[test]
    fn corrupt_or_missing_file_falls_back_to_defaults() {
        let path = temp_file("corrupt");
        assert_eq!(load(&path), Settings::default());
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"{ this is not json").unwrap();
        assert_eq!(load(&path), Settings::default());
        fs::write(&path, b"[1, 2, 3]").unwrap();
        assert_eq!(load(&path), Settings::default());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn invalid_keys_use_default_per_key() {
        let value: Value = serde_json::from_str(
            r#"{"bgWhite":"yes","bgStyle":"other","headMode":"music","audioDevice":5,"idleStrength":9,"musicStrength":0.25,"skin":"cat"}"#,
        )
        .unwrap();
        let s = parse_settings_value(&value);
        assert!(!s.bg_white);
        assert_eq!(s.bg_style, BgStyle::Sticker);
        assert_eq!(s.head_mode, HeadMode::Music);
        assert_eq!(s.audio_device, "");
        assert_eq!(s.idle_strength, 1.0);
        assert_eq!(s.music_strength, 0.25);
        assert_eq!(s.skin, Skin::Default);
    }

    #[test]
    fn write_then_read_roundtrip() {
        let path = temp_file("roundtrip");
        let settings = Settings {
            bg_white: true,
            bg_style: BgStyle::Card,
            head_mode: HeadMode::Music,
            audio_device: "in:Microphone (USB)".into(),
            idle_strength: 0.65,
            music_strength: 2.5,
            skin: Skin::Hutao,
            lang: Lang::Vi,
        };
        write_atomic(&path, &settings).unwrap();
        assert_eq!(load(&path), settings);
        assert!(!path.with_file_name("settings.json.tmp").exists());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn priority_is_default_then_file_then_flags() {
        let file = Settings {
            bg_white: true,
            bg_style: BgStyle::Card,
            head_mode: HeadMode::Music,
            audio_device: "Speakers".into(),
            idle_strength: 0.5,
            music_strength: 1.5,
            skin: Skin::Miku,
            lang: Lang::Vi,
        };
        let cli = CliOverrides {
            bg_white: Some(false),
            head_mode: Some(HeadMode::Idle),
            music_strength: Some(2.0),
            skin: Some(Skin::Cheems),
            ..Default::default()
        };
        let resolved = resolve(file.clone(), &cli);
        assert!(!resolved.bg_white);
        assert_eq!(resolved.bg_style, BgStyle::Card);
        assert_eq!(resolved.head_mode, HeadMode::Idle);
        assert_eq!(resolved.audio_device, "Speakers");
        assert_eq!(resolved.idle_strength, 0.5);
        assert_eq!(resolved.music_strength, 2.0);
        assert_eq!(resolved.skin, Skin::Cheems);

        let untouched = resolve(file, &CliOverrides::default());
        assert_eq!(untouched.bg_white, true);
        assert_eq!(untouched.skin, Skin::Miku);
        assert_eq!(untouched.lang, Lang::Vi);
    }

    #[test]
    fn saver_is_debounced_and_writes_after_500ms() {
        let path = temp_file("saver");
        let initial = Settings::default();
        let saver = Saver::new(path.clone(), initial.clone());
        let t0 = std::time::Instant::now();
        let changed = Settings {
            bg_white: true,
            ..Settings::default()
        };
        saver.observe(changed.clone(), t0);
        saver.flush_if_due(t0 + std::time::Duration::from_millis(300));
        assert!(!path.exists());
        saver.flush_if_due(t0 + std::time::Duration::from_millis(500));
        assert_eq!(load(&path), changed);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn flush_now_writes_only_unsaved_changes() {
        let path = temp_file("flush_now");
        let saver = Saver::new(path.clone(), Settings::default());
        saver.flush_now();
        assert!(!path.exists());
        let changed = Settings { skin: Skin::Miku, ..Settings::default() };
        saver.observe(changed.clone(), std::time::Instant::now());
        saver.flush_now();
        assert_eq!(load(&path), changed);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
