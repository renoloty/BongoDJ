#![cfg_attr(windows, windows_subsystem = "windows")]

mod audio;
mod config;
mod gui;
mod log;
mod map;
mod server;
mod state;
mod sys;
mod update;

use clap::Parser;
use config::{CliOverrides, Saver, Settings};
use map::Mapper;
use midir::{MidiInput, MidiInputConnection};
use serde_json::{json, Value};
use state::{BgStyle, HeadMode, Hub, Lang, Skin};
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Parser, Debug)]
#[command(name = "bongodj", version, about = "DDJ-FLX4 MIDI helper, SSE server and native BongoDJ app")]
struct Args {
    #[arg(long)] list: bool,
    #[arg(long, default_value = "DDJ-FLX4")] device: String,
    #[arg(long, default_value_t = 7777)] port: u16,
    #[arg(long)] root: Option<PathBuf>,
    #[arg(long)] log_raw: bool,
    #[arg(long)] record: Option<PathBuf>,
    #[arg(long)] replay: Option<PathBuf>,
    #[arg(long, requires = "replay")] r#loop: bool,
    #[arg(
        long,
        action = clap::ArgAction::Set,
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::value_parser!(bool)
    )]
    white: Option<bool>,
    #[arg(long = "white-style", value_parser = ["card", "sticker"])]
    white_style: Option<String>,
    #[arg(long = "head", value_parser = ["off", "idle", "music"])]
    head: Option<String>,
    #[arg(long = "audio-device")]
    audio_device: Option<String>,
    #[arg(long = "idle-strength", value_parser = parse_strength_arg)]
    idle_strength: Option<f64>,
    #[arg(long = "music-strength", value_parser = parse_strength_arg)]
    music_strength: Option<f64>,
    #[arg(long = "skin", value_parser = ["default", "miku", "hutao", "cheems"])]
    skin: Option<String>,
    #[arg(long = "lang", value_parser = ["en", "vi"])]
    lang: Option<String>,
    #[arg(long = "fake-beat", value_name = "BPM")] fake_beat: Option<f64>,
    #[arg(long = "record-audio", value_name = "FILE.WAV")] record_audio: Option<PathBuf>,
    #[arg(long = "analyze-audio", value_name = "FILE.WAV")] analyze_audio: Option<PathBuf>,
    #[arg(long = "no-gui")] no_gui: bool,
    #[arg(long = "config", value_name = "PATH")] config: Option<PathBuf>,
    #[arg(long = "gui-shot", value_name = "FILE.PNG")] gui_shot: Option<PathBuf>,
    #[arg(long = "gui-size", value_name = "WxH", value_parser = parse_size_arg)]
    gui_size: Option<(f32, f32)>,
    #[arg(long = "gui-scroll", value_name = "PX", value_parser = parse_scroll_arg)]
    gui_scroll: Option<f32>,
    #[arg(long = "gui-preview-bg", hide = true, value_parser = ["dark", "light", "checker"])]
    gui_preview_bg: Option<String>,
    #[arg(long = "gui-open-combo", hide = true)]
    gui_open_combo: bool,
    /// Set by the updater: the previous version may still hold the port.
    #[arg(long = "after-update", hide = true)]
    after_update: bool,
}

fn parse_strength_arg(value: &str) -> Result<f64, String> {
    let parsed = value.parse::<f64>().map_err(|_| "must be a number from 0 to 3".to_owned())?;
    if parsed.is_finite() && (0.0..=3.0).contains(&parsed) { Ok(parsed) }
    else { Err("must be a number from 0 to 3".to_owned()) }
}

fn parse_size_arg(value: &str) -> Result<(f32, f32), String> {
    let (w, h) = value
        .split_once(['x', 'X'])
        .ok_or_else(|| "expected WxH, e.g. 900x620".to_owned())?;
    let w: f32 = w.parse().map_err(|_| "invalid width".to_owned())?;
    let h: f32 = h.parse().map_err(|_| "invalid height".to_owned())?;
    if w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 {
        Ok((w, h))
    } else {
        Err("the size must be positive".to_owned())
    }
}

fn parse_scroll_arg(value: &str) -> Result<f32, String> {
    let parsed: f32 = value.parse().map_err(|_| "must be a number of pixels".to_owned())?;
    if parsed.is_finite() && parsed >= 0.0 {
        Ok(parsed)
    } else {
        Err("must not be negative".to_owned())
    }
}

fn config_path(args: &Args) -> PathBuf {
    args.config
        .clone()
        .unwrap_or_else(config::default_path)
}

fn resolve_settings(args: &Args) -> Settings {
    let file = config::load(&config_path(args));
    let cli = CliOverrides {
        bg_white: args.white,
        bg_style: args.white_style.as_deref().and_then(BgStyle::parse),
        head_mode: args.head.as_deref().and_then(HeadMode::parse),
        audio_device: args.audio_device.clone(),
        idle_strength: args.idle_strength,
        music_strength: args.music_strength,
        skin: args.skin.as_deref().and_then(Skin::parse),
        lang: args.lang.as_deref().and_then(Lang::parse),
    };
    config::resolve(file, &cli)
}

fn hub_from_settings(settings: &Settings) -> Hub {
    let hub = Hub::with_all_settings(
        settings.bg_white,
        settings.bg_style,
        settings.head_mode,
        settings.audio_device.clone(),
        settings.idle_strength,
        settings.music_strength,
        settings.skin,
    );
    hub.set_lang(settings.lang);
    hub
}

fn spawn_saver(hub: Hub, saver: Saver) {
    let _ = thread::Builder::new().name("settings-saver".into()).spawn(move || loop {
        thread::sleep(Duration::from_millis(100));
        let current = Settings::from_hub(&hub);
        let now = Instant::now();
        saver.observe(current, now);
        saver.flush_if_due(now);
    });
}

fn scan_console_flags(raw: &[OsString]) -> bool {
    raw.iter().skip(1).any(|arg| {
        let text = arg.to_string_lossy();
        matches!(
            text.as_ref(),
            "--no-gui" | "--list" | "--analyze-audio" | "--help" | "-h" | "--version" | "-V"
        ) || text.starts_with("--analyze-audio=")
    })
}

fn main() {
    let raw: Vec<OsString> = std::env::args_os().collect();
    let pre_console = scan_console_flags(&raw);
    if pre_console {
        sys::attach_parent_console();
    }
    let args = match Args::try_parse_from(&raw) {
        Ok(args) => args,
        Err(error) => {
            if !pre_console {
                sys::attach_parent_console();
            }
            let code = if error.use_stderr() { 2 } else { 0 };
            let message = error.render().to_string();
            if error.use_stderr() {
                log::err(format_args!("{}", message.trim_end()));
            } else {
                log::out(format_args!("{}", message.trim_end()));
            }
            std::process::exit(code);
        }
    };
    let console_mode = args.no_gui || args.list || args.analyze_audio.is_some();
    if console_mode {
        if !pre_console {
            sys::attach_parent_console();
        }
        if let Err(error) = run_console(args) {
            log::err(format_args!("Error: {error}"));
            std::process::exit(1);
        }
    } else {
        // --log-raw is a terminal diagnostic, so it keeps its output.
        if args.log_raw { sys::attach_parent_console(); } else { sys::silence_stdio(); }
        let lang = resolve_settings(&args).lang;
        if let Err(error) = run_gui(args) {
            sys::error_box(&format!(
                "{}: {error}\n\n{}: bongodj.exe --no-gui",
                lang.tr("Could not open the BongoDJ window", "Không mở được cửa sổ BongoDJ"),
                lang.tr("It still runs without a window", "Vẫn chạy được không cần cửa sổ"),
            ));
            std::process::exit(1);
        }
    }
}

fn run_console(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    if args.list {
        return list_ports();
    }
    if let Some(path) = &args.analyze_audio {
        return audio::analyze_file(path);
    }
    let settings = resolve_settings(&args);
    let hub = hub_from_settings(&settings);
    let saver = Saver::new(config_path(&args), settings);
    spawn_saver(hub.clone(), saver);
    server::start(args.port, args.root.clone(), hub.clone())?;
    audio::spawn(hub.clone(), args.fake_beat, args.record_audio.clone());
    let files = match &args.root {
        Some(root) => format!("disk {}", root.display()),
        None => format!("embedded, {} files", server::embedded_count()),
    };
    outln!(
        "BongoDJ listening at http://127.0.0.1:{} ({files})",
        args.port
    );
    outln!(
        "  OBS Browser Source: http://127.0.0.1:{}/overlay   monitor: http://127.0.0.1:{}/monitor",
        args.port,
        args.port
    );
    let recorder = args
        .record
        .as_ref()
        .map(|p| File::create(p).map(Mutex::new).map(Arc::new))
        .transpose()?;
    let start = Instant::now();
    if let Some(path) = args.replay {
        return replay_loop(&path, args.r#loop, &hub, recorder, start);
    }
    midi_loop(&args.device, args.log_raw, hub, recorder, start)
}

fn run_gui(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    let settings = resolve_settings(&args);
    let hub = hub_from_settings(&settings);
    let saver = Saver::new(config_path(&args), settings);
    spawn_saver(hub.clone(), saver.clone());
    update::cleanup();
    let updater = update::Updater::new();
    gui::run(gui::GuiArgs {
        hub,
        port: args.port,
        root: args.root,
        device: args.device,
        log_raw: args.log_raw,
        record: args.record,
        replay: args.replay,
        looping: args.r#loop,
        fake_beat: args.fake_beat,
        record_audio: args.record_audio,
        saver,
        size: args.gui_size,
        scroll: args.gui_scroll,
        shot: args.gui_shot,
        preview_bg: args.gui_preview_bg,
        open_combo: args.gui_open_combo,
        after_update: args.after_update,
        updater: updater.clone(),
    })?;
    // The window is closed and the settings are saved: start the new version.
    if let update::Status::Ready(exe) = updater.status() {
        let rest = std::env::args_os().skip(1).filter(|arg| arg != "--after-update");
        std::process::Command::new(exe).args(rest).arg("--after-update").spawn()?;
    }
    Ok(())
}

fn publish(hub: &Hub, rec: &Option<Arc<Mutex<File>>>, value: Value) {
    let transient = matches!(value["type"].as_str(), Some("beat" | "audio" | "settings"));
    if !transient {
        if let Some(file) = rec {
            if let Ok(mut f) = file.lock() {
                let _ = writeln!(f, "{}", value);
                let _ = f.flush();
            }
        }
    }
    hub.publish_value(value);
}

pub(crate) fn device_event(hub: &Hub, rec: &Option<Arc<Mutex<File>>>, connected: bool, name: &str) {
    publish(hub, rec, json!({"type":"device","connected":connected,"name":name}));
}

fn list_ports() -> Result<(), Box<dyn std::error::Error>> {
    let input = MidiInput::new("bongodj")?;
    for (i, port) in input.ports().iter().enumerate() {
        outln!("{i}: {}", input.port_name(port)?);
    }
    Ok(())
}

pub(crate) fn midi_loop(
    device_filter: &str,
    log_raw: bool,
    hub: Hub,
    recorder: Option<Arc<Mutex<File>>>,
    start: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let mut connection: Option<(MidiInputConnection<()>, String)> = None;
    let mut mapper = Mapper::new();
    loop {
        if let Some((_, active_name)) = connection.as_ref() {
            let input = MidiInput::new("bongodj-probe")?;
            let exists = input
                .ports()
                .iter()
                .any(|p| input.port_name(p).map(|n| n == *active_name).unwrap_or(false));
            if !exists {
                let (_, name) = connection.take().unwrap();
                errln!("MIDI device disconnected: {name}");
                device_event(&hub, &recorder, false, &name);
            }
        }
        if connection.is_none() {
            match MidiInput::new("bongodj") {
                Ok(mut input) => {
                    let found = input.ports().into_iter().find_map(|p| {
                        input
                            .port_name(&p)
                            .ok()
                            .filter(|n| n.to_lowercase().contains(&device_filter.to_lowercase()))
                            .map(|n| (p, n))
                    });
                    if let Some((port, name)) = found {
                        input.ignore(midir::Ignore::None);
                        let send = tx.clone();
                        match input.connect(
                            &port,
                            "bongodj-input",
                            move |_stamp, msg, _| {
                                let _ = send.send(msg.to_vec());
                            },
                            (),
                        ) {
                            Ok(conn) => {
                                errln!("MIDI connected: {name}");
                                device_event(&hub, &recorder, true, &name);
                                connection = Some((conn, name));
                            }
                            Err(e) => {
                                errln!("Could not open MIDI input {name}: {e}. Try rebuilding with --features winrt or --features winmidi2.");
                            }
                        }
                    } else {
                        errln!("waiting for device ({device_filter})");
                    }
                }
                Err(e) => errln!(
                    "MIDI initialization failed: {e}. Try rebuilding with --features winrt or --features winmidi2."
                ),
            }
        }
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(bytes) => {
                if log_raw {
                    errln!("raw MIDI: {:02X?}", bytes);
                }
                if let Some(mut e) = mapper.map(&bytes) {
                    e.t = start.elapsed().as_secs_f64() * 1000.0;
                    let v = serde_json::to_value(&e)?;
                    publish(&hub, &recorder, v);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(mpsc::RecvTimeoutError::Disconnected) => thread::sleep(Duration::from_secs(2)),
        }
    }
}

pub(crate) fn replay_loop(
    path: &Path,
    looping: bool,
    hub: &Hub,
    rec: Option<Arc<Mutex<File>>>,
    start: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let file = File::open(path)?;
        let mut previous: Option<f64> = None; // first event plays immediately
        for line in BufReader::new(file).lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let mut value: Value = serde_json::from_str(&line)?;
            if let Some(t) = value["t"].as_f64() {
                let prev = previous.unwrap_or(t);
                let t = t.max(prev);
                thread::sleep(Duration::from_secs_f64(((t - prev) / 1000.0).min(3600.0)));
                previous = Some(t);
            }
            // t is restamped to helper runtime so it matches the snapshot clock (file t only drives pacing)
            if value.get("t").is_some() {
                value["t"] = serde_json::json!(start.elapsed().as_secs_f64() * 1000.0);
            }
            publish(hub, &rec, value);
        }
        if !looping {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Args, parse_scroll_arg, parse_size_arg};
    use clap::Parser;

    #[test]
    fn settings_cli_flags_are_optional_and_parse() {
        let args = Args::try_parse_from(["bongodj"]).unwrap();
        assert_eq!(args.white, None);
        assert_eq!(args.white_style, None);
        assert_eq!(args.head, None);
        assert_eq!(args.audio_device, None);
        assert_eq!(args.idle_strength, None);
        assert_eq!(args.music_strength, None);
        assert_eq!(args.skin, None);
        assert_eq!(args.fake_beat, None);
        assert_eq!(args.record_audio, None);
        assert_eq!(args.analyze_audio, None);
        assert!(!args.no_gui);
        assert_eq!(args.port, 7777);

        let args = Args::try_parse_from(["bongodj", "--white"]).unwrap();
        assert_eq!(args.white, Some(true));
        let args = Args::try_parse_from(["bongodj", "--white", "false"]).unwrap();
        assert_eq!(args.white, Some(false));
        let args = Args::try_parse_from(["bongodj", "--white-style", "card"]).unwrap();
        assert_eq!(args.white_style.as_deref(), Some("card"));
        assert!(Args::try_parse_from(["bongodj", "--white-style", "other"]).is_err());
        let args = Args::try_parse_from([
            "bongodj",
            "--head",
            "music",
            "--audio-device",
            "Speakers",
            "--idle-strength",
            "0.5",
            "--music-strength",
            "3",
            "--fake-beat",
            "124",
            "--skin",
            "miku",
            "--no-gui",
            "--config",
            "x.json",
        ])
        .unwrap();
        assert_eq!(args.head.as_deref(), Some("music"));
        assert_eq!(args.audio_device.as_deref(), Some("Speakers"));
        assert_eq!(args.idle_strength, Some(0.5));
        assert_eq!(args.music_strength, Some(3.0));
        assert_eq!(args.fake_beat, Some(124.0));
        assert_eq!(args.skin.as_deref(), Some("miku"));
        assert!(args.no_gui);
        assert_eq!(args.config, Some(std::path::PathBuf::from("x.json")));
        for skin in ["default", "miku", "hutao", "cheems"] {
            assert_eq!(
                Args::try_parse_from(["bongodj", "--skin", skin])
                    .unwrap()
                    .skin
                    .as_deref(),
                Some(skin)
            );
        }
        assert!(Args::try_parse_from(["bongodj", "--skin", "other"]).is_err());
        assert!(Args::try_parse_from(["bongodj", "--head", "other"]).is_err());
        for flag in ["--idle-strength", "--music-strength"] {
            for value in ["-0.1", "3.1", "NaN", "inf", "nope", ""] {
                assert!(Args::try_parse_from(["bongodj", flag, value]).is_err(), "{flag} {value}");
            }
        }
    }

    #[test]
    fn gui_helpers_parse_sizes_and_scroll() {
        assert_eq!(parse_size_arg("900x620"), Ok((900.0, 620.0)));
        assert_eq!(parse_size_arg("1080X720"), Ok((1080.0, 720.0)));
        assert!(parse_size_arg("900").is_err());
        assert!(parse_size_arg("0x620").is_err());
        assert!(parse_size_arg("axb").is_err());
        assert_eq!(parse_scroll_arg("120"), Ok(120.0));
        assert!(parse_scroll_arg("-1").is_err());
        assert!(parse_scroll_arg("abc").is_err());
    }
}
