//! Preview logic ported from `web/overlay/{bob,paw,overlay}.js` and the
//! egui/GPU renderer for the skin composition. All coordinates come from
//! `skin.json`; nothing is hard-coded to the default art.

use super::skin::SkinTex;
use crate::state::{BgStyle, HeadMode};
use eframe::egui::{
    self, pos2, vec2, Color32, Painter, Pos2, Rect, Shape, TextureId,
};
use egui::epaint::Mesh;
use serde_json::Value;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

// ---------------------------------------------------------------------------
// bob.js port
// ---------------------------------------------------------------------------

fn js_clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

fn smoothstep(v: f64) -> f64 {
    v * v * (3.0 - 2.0 * v)
}

pub fn strength_from(value: f64, fallback: f64) -> f64 {
    if value.is_finite() && (0.0..=3.0).contains(&value) {
        value
    } else if fallback.is_finite() {
        js_clamp(fallback, 0.0, 3.0)
    } else {
        1.0
    }
}

pub fn conf_eff(conf: f64, strength: f64) -> f64 {
    let c = if conf.is_finite() { js_clamp(conf, 0.0, 1.0) } else { 0.0 };
    (1.0 - (1.0 - c).powf(1.0 + strength_from(strength, 1.0))).max(0.6)
}

fn idle_dy(t: f64) -> f64 {
    0.275 * (TAU * t / 5900.0 + 0.4).sin()
        + 0.15 * (TAU * t / 4300.0 + 2.1).sin()
        + 0.075 * (TAU * t / 6700.0 + 4.4).sin()
}

fn idle_theta(t: f64) -> f64 {
    0.2375 * (TAU * t / 6100.0 + 1.7).sin()
        + 0.1625 * (TAU * t / 3700.0 + 3.5).sin()
        + 0.0875 * (TAU * t / 5200.0 + 0.2).sin()
}

#[derive(Clone, Debug)]
pub struct BobState {
    pub mode: HeadMode,
    pub audio_active: bool,
    last_at: f64,
    last_beat_at: f64,
    bpm: f64,
    conf: f64,
    phase: i32,
    beat_count: i64,
    tilt_dir: f64,
    idle_strength: f64,
    music_strength: f64,
    idle_target: f64,
    music_target: f64,
    idle_from: f64,
    music_from: f64,
    strengths_at: f64,
    pub dy: f64,
    pub theta: f64,
}

impl BobState {
    pub fn new(mode: HeadMode) -> Self {
        Self {
            mode,
            audio_active: true,
            last_at: 0.0,
            last_beat_at: f64::NEG_INFINITY,
            bpm: 124.0,
            conf: 0.0,
            phase: 0,
            beat_count: 0,
            tilt_dir: 1.0,
            idle_strength: 1.0,
            music_strength: 1.0,
            idle_target: 1.0,
            music_target: 1.0,
            idle_from: 1.0,
            music_from: 1.0,
            strengths_at: 0.0,
            dy: 0.0,
            theta: 0.0,
        }
    }

    pub fn set_mode(&mut self, mode: HeadMode, now: f64) {
        if self.mode != mode {
            self.mode = mode;
            if mode != HeadMode::Music {
                self.last_beat_at = f64::NEG_INFINITY;
            }
        }
        if now.is_finite() {
            self.last_at = now;
        }
    }

    pub fn set_audio(&mut self, active: bool) {
        self.audio_active = active;
    }

    pub fn set_strengths(&mut self, idle: f64, music: f64, now: f64, immediate: bool) {
        let next_idle = strength_from(idle, self.idle_target);
        let next_music = strength_from(music, self.music_target);
        if self.idle_target == next_idle && self.music_target == next_music && !immediate {
            return;
        }
        let t = if now.is_finite() { now } else { self.last_at };
        self.idle_from = if immediate { next_idle } else { self.idle_strength };
        self.music_from = if immediate { next_music } else { self.music_strength };
        self.idle_target = next_idle;
        self.music_target = next_music;
        self.strengths_at = t;
        if immediate {
            self.idle_strength = next_idle;
            self.music_strength = next_music;
        }
    }

    fn update_strengths(&mut self, t: f64) {
        let u = js_clamp((t - self.strengths_at) / 200.0, 0.0, 1.0);
        let k = smoothstep(u);
        self.idle_strength = self.idle_from + (self.idle_target - self.idle_from) * k;
        self.music_strength = self.music_from + (self.music_target - self.music_from) * k;
        if u == 1.0 {
            self.idle_strength = self.idle_target;
            self.music_strength = self.music_target;
        }
    }

    pub fn beat(&mut self, bpm: f64, conf: f64, phase: f64, now: f64) {
        if self.mode != HeadMode::Music {
            return;
        }
        let t = if now.is_finite() { now } else { 0.0 };
        if bpm.is_finite() {
            self.bpm = js_clamp(bpm, 60.0, 200.0);
        }
        self.conf = if conf.is_finite() { js_clamp(conf, 0.0, 1.0) } else { 0.0 };
        self.phase = (((phase as i32) % 4) + 4) % 4;
        if self.phase == 0 {
            self.tilt_dir = if self.beat_count % 2 == 0 { 1.0 } else { -1.0 };
        }
        self.beat_count += 1;
        self.last_beat_at = t;
        self.last_at = t;
    }

    pub fn update(&mut self, now: f64, head: Option<&HeadSpec>) -> (f64, f64) {
        let t = if now.is_finite() { now } else { 0.0 };
        let previous = if self.last_at != 0.0 { self.last_at } else { t - 16.0 };
        let dt = js_clamp((t - previous) / 1000.0, 0.0, 0.1);
        self.last_at = t;
        let nod = head.map(|h| h.nod_px.max(0.0)).unwrap_or(0.0);
        let tilt = head.map(|h| h.tilt_deg.max(0.0)).unwrap_or(0.0) * PI / 180.0;
        self.update_strengths(t);
        let idle_strength = self.idle_strength;
        let music_strength = self.music_strength;
        let mut target_dy = 0.0;
        let mut target_theta = 0.0;
        let tau;
        match self.mode {
            HeadMode::Off => {
                tau = 0.09;
            }
            HeadMode::Idle => {
                target_dy = idle_dy(t) * nod * idle_strength;
                target_theta = idle_theta(t) * tilt * idle_strength;
                tau = 0.12;
            }
            HeadMode::Music => {
                let fresh = self.audio_active && t - self.last_beat_at <= 2000.0;
                if fresh {
                    let interval = 60000.0 / self.bpm;
                    let elapsed = (t - self.last_beat_at).max(0.0);
                    let attack = 70.0;
                    let hold = 25.0;
                    let release = (interval * 0.6).max(100.0);
                    let mut pulse;
                    if elapsed < attack {
                        pulse = smoothstep(elapsed / attack);
                        tau = 0.004;
                    } else if elapsed < attack + hold {
                        pulse = 1.0;
                        tau = 0.025;
                    } else {
                        let release_u = js_clamp((elapsed - attack - hold) / (release - hold), 0.0, 1.0);
                        pulse = (1.0 - release_u).powi(3);
                        tau = 0.025;
                        if music_strength >= 1.3 {
                            if release_u > 0.55 {
                                let bounce_u = (release_u - 0.55) / 0.45;
                                let hop = 0.15 * js_clamp((music_strength - 1.3) / 0.3, 0.0, 1.0);
                                pulse -= hop * (PI * bounce_u).sin();
                            }
                        }
                    }
                    let strong = self.phase == 0;
                    let effective_conf = conf_eff(self.conf, music_strength);
                    target_dy = nod
                        * music_strength
                        * effective_conf
                        * if strong { 1.0 } else { 0.78 }
                        * pulse;
                    target_theta = tilt
                        * music_strength
                        * effective_conf
                        * self.tilt_dir
                        * if strong { 0.85 } else { 0.3 }
                        * pulse;
                } else {
                    target_dy = idle_dy(t) * nod * idle_strength;
                    target_theta = idle_theta(t) * tilt * idle_strength;
                    tau = 0.22;
                }
            }
        }
        let k = if dt > 0.0 { 1.0 - (-dt / tau).exp() } else { 0.0 };
        self.dy += (target_dy - self.dy) * k;
        self.theta += (target_theta - self.theta) * k;
        self.dy = js_clamp(self.dy, -3.0 * nod, 3.0 * nod);
        self.theta = js_clamp(self.theta, -2.0 * tilt, 2.0 * tilt);
        (self.dy, self.theta)
    }
}

// ---------------------------------------------------------------------------
// paw.js port
// ---------------------------------------------------------------------------

pub const MIN_BTN_HOLD_MS: f64 = 80.0;
pub const AXIS_HOLD_MS: f64 = 250.0;
pub const KNOB_TOGGLE_DELTA: f64 = 0.02;
pub const MAX_PRESS_MS: f64 = 60000.0;
pub const SCRATCH_MEMORY_MS: f64 = 300.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Owner {
    Deck,
    Channel,
}

#[derive(Clone, Copy)]
struct ControlInfo {
    owner: Owner,
    pose: &'static str,
    offset: Option<&'static str>,
}

fn control_info(base: &str) -> Option<ControlInfo> {
    match base {
        "play" => Some(ControlInfo { owner: Owner::Deck, pose: "play", offset: None }),
        "cue" => Some(ControlInfo { owner: Owner::Deck, pose: "cue", offset: None }),
        // Pad poses are dynamic: `pad_N_M` becomes pose `pad_<M>`.
        "pad" => Some(ControlInfo { owner: Owner::Deck, pose: "pad", offset: None }),
        "jog_touch" => Some(ControlInfo { owner: Owner::Deck, pose: "jog", offset: None }),
        "jog" => Some(ControlInfo { owner: Owner::Deck, pose: "jog", offset: None }),
        "jog_edge" => Some(ControlInfo { owner: Owner::Deck, pose: "jog", offset: None }),
        "eq_hi" => Some(ControlInfo { owner: Owner::Channel, pose: "knob", offset: Some("hi") }),
        "eq_mid" => Some(ControlInfo { owner: Owner::Channel, pose: "knob", offset: None }),
        "eq_low" => Some(ControlInfo { owner: Owner::Channel, pose: "knob", offset: Some("low") }),
        "filter" => Some(ControlInfo { owner: Owner::Channel, pose: "knob", offset: Some("filter") }),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
struct ParsedControl {
    id: String,
    base: String,
    deck: Option<char>,
    pad: Option<u8>,
}

fn parse_control(id: &str) -> Option<ParsedControl> {
    if id.is_empty() {
        return None;
    }
    if let Some(rest) = id.strip_prefix("pad_") {
        let bytes = rest.as_bytes();
        if bytes.len() == 3
            && (bytes[0] == b'1' || bytes[0] == b'2')
            && bytes[1] == b'_'
            && (b'1'..=b'8').contains(&bytes[2])
        {
            return Some(ParsedControl {
                id: id.to_owned(),
                base: "pad".to_owned(),
                deck: Some(bytes[0] as char),
                pad: Some(bytes[2] - b'0'),
            });
        }
        return None;
    }
    if id.len() > 2 {
        let (base, tail) = id.split_at(id.len() - 2);
        if (tail == "_1" || tail == "_2") && control_info(base).is_some() {
            return Some(ParsedControl {
                id: id.to_owned(),
                base: base.to_owned(),
                deck: tail.chars().nth(1),
                pad: None,
            });
        }
    }
    if control_info(id).is_some() {
        return Some(ParsedControl {
            id: id.to_owned(),
            base: id.to_owned(),
            deck: None,
            pad: None,
        });
    }
    None
}

fn control_pose(parsed: &ParsedControl, info: ControlInfo) -> String {
    if info.pose == "pad" {
        format!("pad_{}", parsed.pad.unwrap_or(1))
    } else {
        info.pose.to_owned()
    }
}

#[derive(Clone, Debug)]
struct PawRecord {
    id: String,
    kind: String,
    pose: String,
    offset: Option<String>,
    down: bool,
    press_at: f64,
    expiry: f64,
    last_at: f64,
    last_delta_at: f64,
    seq: u64,
    value: f64,
    alt: bool,
    scratch: Option<char>,
}

#[derive(Clone, Debug)]
struct Paw {
    records: HashMap<String, PawRecord>,
    last_activity: f64,
}

impl Paw {
    fn new() -> Self {
        Self {
            records: HashMap::new(),
            last_activity: f64::NEG_INFINITY,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PawPose {
    pub side: usize,
    pub pose: String,
    pub control: Option<String>,
    pub kind: Option<String>,
    pub offset: Option<String>,
    pub value: Option<f64>,
    pub scratch: Option<char>,
}

#[derive(Clone, Debug)]
pub struct PawState {
    pub deck_on_screen: [usize; 2],
    pub channel_on_screen: [usize; 2],
    paws: [Paw; 2],
    mixer_owner: HashMap<String, usize>,
    seq: u64,
    last_activity: f64,
    last_event: Option<(String, String, f64, f64, usize)>,
}

impl PawState {
    pub fn new(deck_on_screen: [usize; 2], channel_on_screen: [usize; 2]) -> Self {
        Self {
            deck_on_screen,
            channel_on_screen,
            paws: [Paw::new(), Paw::new()],
            mixer_owner: HashMap::new(),
            seq: 0,
            last_activity: f64::NEG_INFINITY,
            last_event: None,
        }
    }

    fn side_of(map: [usize; 2], deck: Option<char>) -> usize {
        match deck {
            Some('1') => map[0],
            Some('2') => map[1],
            _ => 1,
        }
    }

    fn fixed_side(&self, info: ControlInfo, deck: Option<char>) -> Option<usize> {
        match info.owner {
            Owner::Deck => Some(Self::side_of(self.deck_on_screen, deck)),
            Owner::Channel => Some(Self::side_of(self.channel_on_screen, deck)),
        }
    }

    fn prune(&mut self, side: usize, now: f64) {
        let mut removed = Vec::new();
        {
            let paw = &mut self.paws[side];
            for (id, rec) in paw.records.iter_mut() {
                if rec.down && now - rec.press_at > MAX_PRESS_MS {
                    rec.down = false;
                    rec.expiry = now;
                }
                if !rec.down && now >= rec.expiry {
                    removed.push(id.clone());
                }
            }
            for id in &removed {
                paw.records.remove(id);
                if self.mixer_owner.get(id) == Some(&side) {
                    self.mixer_owner.remove(id);
                }
            }
        }
    }

    fn is_live(rec: &PawRecord, now: f64) -> bool {
        if rec.kind == "btn" || rec.kind == "touch" {
            rec.down || now < rec.expiry
        } else {
            now < rec.expiry
        }
    }

    fn choose_record(&self, side: usize, now: f64) -> Option<PawRecord> {
        let mut best_touch: Option<&PawRecord> = None;
        let mut best_btn: Option<&PawRecord> = None;
        let mut best_axis: Option<&PawRecord> = None;
        for rec in self.paws[side].records.values() {
            if !Self::is_live(rec, now) {
                continue;
            }
            if rec.kind == "touch" {
                if best_touch.is_none_or(|b| rec.seq > b.seq) {
                    best_touch = Some(rec);
                }
            } else if rec.kind == "btn" {
                if best_btn.is_none_or(|b| rec.seq > b.seq) {
                    best_btn = Some(rec);
                }
            } else if best_axis.is_none_or(|b| rec.seq > b.seq) {
                best_axis = Some(rec);
            }
        }
        best_touch.or(best_btn).or(best_axis).cloned()
    }

    pub fn pose_for(&mut self, side: usize, now: f64) -> PawPose {
        let t = if now.is_finite() { now } else { 0.0 };
        self.prune(side, t);
        let Some(rec) = self.choose_record(side, t) else {
            return PawPose {
                side,
                pose: "up".to_owned(),
                control: None,
                kind: None,
                offset: None,
                value: None,
                scratch: None,
            };
        };
        let mut pose = rec.pose.clone();
        if rec.pose == "knob" {
            pose = if rec.alt { "knob_b" } else { "knob_a" }.to_owned();
        }
        if rec.kind == "touch" {
            pose = match rec.scratch {
                Some('a') => "scratch_a",
                Some('b') => "scratch_b",
                _ => "jog",
            }
            .to_owned();
        }
        PawPose {
            side,
            pose,
            control: Some(rec.id),
            kind: Some(rec.kind),
            offset: rec.offset,
            value: Some(rec.value),
            scratch: rec.scratch,
        }
    }

    fn is_busy(&mut self, side: usize, now: f64) -> bool {
        self.pose_for(side, now).pose != "up"
    }

    fn mixer_side(&mut self, id: &str, now: f64) -> usize {
        if let Some(&owner) = self.mixer_owner.get(id) {
            if self.paws[owner].records.contains_key(id) {
                return owner;
            }
            self.mixer_owner.remove(id);
        }
        let busy_l = self.is_busy(0, now);
        let busy_r = self.is_busy(1, now);
        let side = if busy_l != busy_r {
            if busy_l { 1 } else { 0 }
        } else if self.paws[1].last_activity >= self.paws[0].last_activity {
            1
        } else {
            0
        };
        self.mixer_owner.insert(id.to_owned(), side);
        side
    }

    fn new_record(parsed: &ParsedControl, info: ControlInfo, kind: &str, now: f64, seq: u64) -> PawRecord {
        PawRecord {
            id: parsed.id.clone(),
            kind: kind.to_owned(),
            pose: control_pose(parsed, info),
            offset: info.offset.map(str::to_owned),
            down: false,
            press_at: now,
            expiry: now,
            last_at: now,
            last_delta_at: f64::NEG_INFINITY,
            seq,
            value: 0.0,
            alt: false,
            scratch: None,
        }
    }

    pub fn apply(&mut self, id: &str, kind: &str, value: f64, now: f64) -> Option<usize> {
        let parsed = parse_control(id)?;
        let info = control_info(&parsed.base)?;
        if !matches!(kind, "btn" | "touch" | "abs" | "rel") || !value.is_finite() {
            return None;
        }
        let t = if now.is_finite() { now } else { 0.0 };
        let side = match self.fixed_side(info, parsed.deck) {
            Some(side) => side,
            None => self.mixer_side(id, t),
        };
        self.prune(side, t);
        let existing = self.paws[side].records.get(id).cloned();
        self.seq += 1;
        let seq = self.seq;
        self.paws[side].last_activity = t;
        self.last_activity = t;
        self.last_event = Some((id.to_owned(), kind.to_owned(), value, t, side));

        if kind == "btn" || kind == "touch" {
            let down = value >= 0.5;
            if down {
                let mut rec = match existing {
                    Some(rec) if rec.kind == kind => rec,
                    _ => Self::new_record(&parsed, info, kind, t, seq),
                };
                rec.down = true;
                rec.press_at = t;
                rec.expiry = t + MAX_PRESS_MS;
                rec.last_at = t;
                rec.seq = seq;
                rec.value = value;
                rec.pose = control_pose(&parsed, info);
                rec.offset = info.offset.map(str::to_owned);
                rec.alt = false;
                rec.scratch = None;
                self.paws[side].records.insert(id.to_owned(), rec);
            } else if let Some(mut rec) = existing {
                if rec.kind == kind {
                    // A release keeps the press `seq` (see paw.js): an older
                    // button must not pull the paw back from a newer one.
                    rec.down = false;
                    rec.value = value;
                    rec.last_at = t;
                    rec.scratch = None;
                    rec.expiry = t.max(rec.press_at + MIN_BTN_HOLD_MS);
                    self.paws[side].records.insert(id.to_owned(), rec);
                }
            }
            return Some(side);
        }

        if kind == "abs" {
            let is_new = existing.as_ref().is_none_or(|rec| rec.kind != "abs");
            let mut rec = if is_new {
                Self::new_record(&parsed, info, "abs", t, seq)
            } else {
                existing.clone().unwrap()
            };
            let diff = (value - rec.value).abs();
            if !is_new && info.pose == "knob" && diff > KNOB_TOGGLE_DELTA {
                rec.alt = !rec.alt;
            }
            rec.value = value;
            rec.last_at = t;
            rec.seq = seq;
            rec.expiry = t + AXIS_HOLD_MS;
            rec.pose = control_pose(&parsed, info);
            rec.offset = info.offset.map(str::to_owned);
            self.paws[side].records.insert(id.to_owned(), rec);
            return Some(side);
        }

        // kind === "rel"
        if parsed.base == "jog" {
            if let Some(deck) = parsed.deck {
                let touch_id = format!("jog_touch_{deck}");
                let touch = self.paws[side].records.get(&touch_id).cloned();
                if let Some(mut touch) = touch {
                    if touch.down {
                        if value > 0.0 {
                            touch.scratch = Some('a');
                        } else if value < 0.0 {
                            touch.scratch = Some('b');
                        }
                        touch.last_delta_at = t;
                        touch.last_at = t;
                        touch.seq = seq;
                        touch.value = value;
                        self.paws[side].records.insert(touch_id, touch);
                        return Some(side);
                    }
                }
            }
        }
        let is_new = existing.as_ref().is_none_or(|rec| rec.kind != "rel");
        let mut rec = if is_new {
            Self::new_record(&parsed, info, "rel", t, seq)
        } else {
            existing.unwrap()
        };
        rec.value = value;
        rec.last_at = t;
        rec.seq = seq;
        rec.expiry = t + AXIS_HOLD_MS;
        rec.pose = control_pose(&parsed, info);
        rec.offset = info.offset.map(str::to_owned);
        self.paws[side].records.insert(id.to_owned(), rec);
        Some(side)
    }

    pub fn is_scratching(&self, now: f64, memory: f64) -> bool {
        let t = if now.is_finite() { now } else { 0.0 };
        for side in 0..2 {
            for rec in self.paws[side].records.values() {
                if rec.kind == "touch"
                    && rec.down
                    && rec.scratch.is_some()
                    && t - rec.last_delta_at <= memory
                {
                    return true;
                }
            }
        }
        false
    }
}

pub fn asset_chain(pose: &str) -> &'static [&'static str] {
    match pose {
        "scratch_a" => &["scratch_a", "jog", "up"],
        "scratch_b" => &["scratch_b", "jog", "up"],
        "play" => &["play"],
        "cue" => &["cue"],
        // Pad poses have no fallback either (CONTRACTS §8): missing art keeps
        // the previous paw pose while the pad still lights.
        "pad_1" => &["pad_1"],
        "pad_2" => &["pad_2"],
        "pad_3" => &["pad_3"],
        "pad_4" => &["pad_4"],
        "pad_5" => &["pad_5"],
        "pad_6" => &["pad_6"],
        "pad_7" => &["pad_7"],
        "pad_8" => &["pad_8"],
        "up" => &["up"],
        "jog" => &["jog", "up"],
        "knob_a" => &["knob_a", "up"],
        "knob_b" => &["knob_b", "up"],
        "knob_filter" => &["knob_filter", "up"],
        "knob_low" => &["knob_low", "up"],
        "knob_mid" => &["knob_mid", "up"],
        "knob_hi" => &["knob_hi", "up"],
        "fader" => &["fader", "up"],
        "xfader" => &["xfader", "up"],
        _ => &["up"],
    }
}

// ---------------------------------------------------------------------------
// skin.json model (merged value -> typed model)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct HeadSpec {
    pub pivot: Option<[f32; 2]>,
    pub nod_px: f64,
    pub tilt_deg: f64,
    pub clip: Option<Vec<[f32; 2]>>,
}

#[derive(Clone, Debug)]
pub struct JogSpec {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub rot: f32,
}

// Knob slots, shared by the skin parser and the value routing so that each
// control turns the knob drawn at its own skin position.
const KNOB_FILTER: usize = 0;
const KNOB_LOW: usize = 1;
const KNOB_MID: usize = 2;
const KNOB_HI: usize = 3;

#[derive(Clone, Debug, Default)]
pub struct KnobSide {
    pub rx: Option<f32>,
    pub bands: [Option<[f32; 2]>; 4], // indexed by KNOB_*
}

#[derive(Clone, Debug)]
pub struct FaderSpec {
    pub from: [f32; 2],
    pub to: [f32; 2],
}

#[derive(Clone, Debug, Default)]
pub struct ButtonSpec {
    pub play: Option<[f32; 2]>,
    pub cue: Option<[f32; 2]>,
}

#[derive(Clone, Debug)]
pub struct PadsSpec {
    /// Pad centres per screen side (L = 0, R = 1), pads 1..8 at index 0..8.
    pub pos: [[Option<[f32; 2]>; 8]; 2],
    pub size: [f32; 2],
}

impl Default for PadsSpec {
    fn default() -> Self {
        Self {
            pos: [[None; 8]; 2],
            size: [32.0, 18.0],
        }
    }
}

#[derive(Clone, Debug)]
pub struct SkinModel {
    pub canvas: [f32; 2],
    pub deck_on_screen: [usize; 2],
    pub channel_on_screen: [usize; 2],
    pub jogs: [Option<JogSpec>; 2],
    pub knobs: [Option<KnobSide>; 2],
    pub faders_lr: [Option<FaderSpec>; 2],
    pub fader_x: Option<FaderSpec>,
    pub paw_knob_offset: [HashMap<String, [f32; 2]>; 2],
    pub layers: Vec<String>,
    pub head: Option<HeadSpec>,
    pub buttons: [Option<ButtonSpec>; 2],
    pub pads: Option<PadsSpec>,
    pub mirror_paws: bool,
    pub pixelated: bool,
}

impl Default for SkinModel {
    fn default() -> Self {
        Self {
            canvas: [1600.0, 900.0],
            deck_on_screen: [1, 0],
            channel_on_screen: [1, 0],
            jogs: [None, None],
            knobs: [None, None],
            faders_lr: [None, None],
            fader_x: None,
            paw_knob_offset: [HashMap::new(), HashMap::new()],
            layers: vec![
                "deck_base".into(),
                "@moving".into(),
                "@face".into(),
                "@paws".into(),
            ],
            head: None,
            buttons: [None, None],
            pads: None,
            mirror_paws: false,
            pixelated: false,
        }
    }
}

fn num(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64).filter(|v| v.is_finite())
}

fn pair(value: Option<&Value>) -> Option<[f32; 2]> {
    let arr = value?.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    let x = num(arr.get(0))?;
    let y = num(arr.get(1))?;
    Some([x as f32, y as f32])
}

fn side_index(name: &str) -> Option<usize> {
    match name {
        "L" => Some(0),
        "R" => Some(1),
        _ => None,
    }
}

fn parse_side_map(value: Option<&Value>) -> Option<[usize; 2]> {
    let map = value?.as_object()?;
    let one = map.get("1").and_then(Value::as_str).and_then(side_index);
    let two = map.get("2").and_then(Value::as_str).and_then(side_index);
    match (one, two) {
        (Some(a), Some(b)) => Some([a, b]),
        _ => None,
    }
}

fn parse_head(value: Option<&Value>) -> Option<HeadSpec> {
    let obj = value?.as_object()?;
    let pivot = pair(obj.get("pivot"));
    let nod_px = num(obj.get("nodPx")).unwrap_or(0.0).max(0.0);
    let tilt_deg = num(obj.get("tiltDeg")).unwrap_or(0.0).max(0.0);
    let clip = obj.get("clip").and_then(Value::as_array).and_then(|points| {
        if points.len() < 3 {
            return None;
        }
        let mut out = Vec::with_capacity(points.len());
        for point in points {
            out.push(pair(Some(point))?);
        }
        Some(out)
    });
    Some(HeadSpec {
        pivot,
        nod_px,
        tilt_deg,
        clip,
    })
}

pub fn parse_skin_model(merged: &Value) -> SkinModel {
    let mut model = SkinModel::default();
    let Some(obj) = merged.as_object() else {
        return model;
    };
    if let Some(canvas) = pair(obj.get("canvas")) {
        if canvas[0] > 0.0 && canvas[1] > 0.0 {
            model.canvas = canvas;
        }
    }
    if let Some(map) = parse_side_map(obj.get("deckOnScreen")) {
        model.deck_on_screen = map;
    }
    model.channel_on_screen = parse_side_map(obj.get("channelOnScreen")).unwrap_or(model.deck_on_screen);
    if let Some(layers) = obj.get("layers").and_then(Value::as_array) {
        let list: Vec<String> = layers
            .iter()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if !list.is_empty() {
            model.layers = list;
        }
    }
    model.head = parse_head(obj.get("head"));
    model.mirror_paws = obj.get("mirrorPaws").and_then(Value::as_bool).unwrap_or(false);
    model.pixelated = obj.get("pixelated").and_then(Value::as_bool).unwrap_or(false);

    if let Some(jogs) = obj.get("jogs").and_then(Value::as_object) {
        for (key, value) in jogs {
            let Some(side) = side_index(key) else { continue };
            let Some(spec) = value.as_object() else { continue };
            let cx = num(spec.get("cx")).unwrap_or(0.0) as f32;
            let cy = num(spec.get("cy")).unwrap_or(0.0) as f32;
            let rx = num(spec.get("rx")).filter(|v| *v != 0.0).unwrap_or(200.0) as f32;
            let ry = num(spec.get("ry")).filter(|v| *v != 0.0).unwrap_or(200.0) as f32;
            let rot = num(spec.get("rot")).unwrap_or(0.0) as f32;
            model.jogs[side] = Some(JogSpec { cx, cy, rx, ry, rot });
        }
    }

    if let Some(knobs) = obj.get("knobs").and_then(Value::as_object) {
        for (key, value) in knobs {
            let Some(side) = side_index(key) else { continue };
            let Some(spec) = value.as_object() else { continue };
            let mut side_spec = KnobSide {
                rx: num(spec.get("rx")).filter(|v| *v != 0.0).map(|v| v as f32),
                ..Default::default()
            };
            for (band, index) in [("filter", KNOB_FILTER), ("low", KNOB_LOW), ("mid", KNOB_MID), ("hi", KNOB_HI)] {
                side_spec.bands[index] = pair(spec.get(band));
            }
            model.knobs[side] = Some(side_spec);
        }
    }

    if let Some(faders) = obj.get("faders").and_then(Value::as_object) {
        if let Some(f) = faders.get("L").and_then(|v| v.as_object()) {
            if let (Some(from), Some(to)) = (pair(f.get("from")), pair(f.get("to"))) {
                model.faders_lr[0] = Some(FaderSpec { from, to });
            }
        }
        if let Some(f) = faders.get("R").and_then(|v| v.as_object()) {
            if let (Some(from), Some(to)) = (pair(f.get("from")), pair(f.get("to"))) {
                model.faders_lr[1] = Some(FaderSpec { from, to });
            }
        }
        if let Some(f) = faders.get("x").and_then(|v| v.as_object()) {
            if let (Some(from), Some(to)) = (pair(f.get("from")), pair(f.get("to"))) {
                model.fader_x = Some(FaderSpec { from, to });
            }
        }
    }

    if let Some(paws) = obj.get("paws").and_then(Value::as_object) {
        for (key, value) in paws {
            let Some(side) = side_index(key) else { continue };
            let Some(offsets) = value.get("knobOffset").and_then(Value::as_object) else {
                continue;
            };
            for (band, offset) in offsets {
                if let Some(pair) = pair(Some(offset)) {
                    model.paw_knob_offset[side].insert(band.clone(), pair);
                }
            }
        }
    }

    if let Some(buttons) = obj.get("buttons").and_then(Value::as_object) {
        for (key, value) in buttons {
            let Some(side) = side_index(key) else { continue };
            let Some(spec) = value.as_object() else { continue };
            let play = pair(spec.get("play"));
            let cue = pair(spec.get("cue"));
            if play.is_some() || cue.is_some() {
                model.buttons[side] = Some(ButtonSpec { play, cue });
            }
        }
    }
    model.pads = parse_pads(obj.get("pads"));
    model
}

/// Parse the optional `pads` block (CONTRACTS §8). Any malformed part is
/// ignored: a skin without `pads` simply keeps no pad positions.
fn parse_pads(value: Option<&Value>) -> Option<PadsSpec> {
    let obj = value?.as_object()?;
    let mut spec = PadsSpec::default();
    if let Some(size) = pair(obj.get("size")) {
        if size[0] > 0.0 && size[1] > 0.0 {
            spec.size = size;
        }
    }
    for (key, value) in obj {
        let Some(side) = side_index(key) else { continue };
        let Some(map) = value.as_object() else { continue };
        for (pad_key, pos_value) in map {
            let Some(index) = pad_index(pad_key) else { continue };
            if let Some(pos) = pair(Some(pos_value)) {
                spec.pos[side][index] = Some(pos);
            }
        }
    }
    Some(spec)
}

fn pad_index(key: &str) -> Option<usize> {
    match key {
        "1" => Some(0),
        "2" => Some(1),
        "3" => Some(2),
        "4" => Some(3),
        "5" => Some(4),
        "6" => Some(5),
        "7" => Some(6),
        "8" => Some(7),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// polygon clipping with UV interpolation (head.clip)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipVertex {
    pub x: f64,
    pub y: f64,
    pub u: f64,
    pub v: f64,
}

fn edge_cross(ax: f64, ay: f64, bx: f64, by: f64, px: f64, py: f64) -> f64 {
    (bx - ax) * (py - ay) - (by - ay) * (px - ax)
}

fn signed_distance(ax: f64, ay: f64, bx: f64, by: f64, p: &ClipVertex, sign: f64) -> f64 {
    edge_cross(ax, ay, bx, by, p.x, p.y) * sign
}

/// Clip a convex textured polygon (e.g. the rotated head quad) against a fixed
/// convex polygon. Intersection vertices interpolate UV along the clipped edge.
pub fn clip_textured_polygon(poly: &[ClipVertex], clip: &[[f32; 2]]) -> Vec<ClipVertex> {
    if clip.len() < 3 || poly.is_empty() {
        return poly.to_vec();
    }
    let clip_pts: Vec<(f64, f64)> = clip.iter().map(|p| (p[0] as f64, p[1] as f64)).collect();
    if clip_pts.iter().any(|(x, y)| !x.is_finite() || !y.is_finite()) {
        return poly.to_vec();
    }
    // Signed area determines which side is "inside".
    let mut area = 0.0;
    for i in 0..clip_pts.len() {
        let (x1, y1) = clip_pts[i];
        let (x2, y2) = clip_pts[(i + 1) % clip_pts.len()];
        area += x1 * y2 - x2 * y1;
    }
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut output = poly.to_vec();
    for i in 0..clip_pts.len() {
        let (ax, ay) = clip_pts[i];
        let (bx, by) = clip_pts[(i + 1) % clip_pts.len()];
        if output.is_empty() {
            break;
        }
        let input = std::mem::take(&mut output);
        let mut prev = *input.last().unwrap();
        let mut prev_d = signed_distance(ax, ay, bx, by, &prev, sign);
        for curr in input {
            let curr_d = signed_distance(ax, ay, bx, by, &curr, sign);
            let curr_in = curr_d >= 0.0;
            let prev_in = prev_d >= 0.0;
            if curr_in {
                if !prev_in {
                    let t = prev_d / (prev_d - curr_d);
                    output.push(ClipVertex {
                        x: prev.x + (curr.x - prev.x) * t,
                        y: prev.y + (curr.y - prev.y) * t,
                        u: prev.u + (curr.u - prev.u) * t,
                        v: prev.v + (curr.v - prev.v) * t,
                    });
                }
                output.push(curr);
            } else if prev_in {
                let t = prev_d / (prev_d - curr_d);
                output.push(ClipVertex {
                    x: prev.x + (curr.x - prev.x) * t,
                    y: prev.y + (curr.y - prev.y) * t,
                    u: prev.u + (curr.u - prev.u) * t,
                    v: prev.v + (curr.v - prev.v) * t,
                });
            }
            prev = curr;
            prev_d = curr_d;
        }
    }
    output
}

// ---------------------------------------------------------------------------
// affine helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
struct Aff {
    m00: f64,
    m01: f64,
    m02: f64,
    m10: f64,
    m11: f64,
    m12: f64,
}

impl Aff {
    fn translate(x: f64, y: f64) -> Self {
        Self { m00: 1.0, m01: 0.0, m02: x, m10: 0.0, m11: 1.0, m12: y }
    }
    fn scale(x: f64, y: f64) -> Self {
        Self { m00: x, m01: 0.0, m02: 0.0, m10: 0.0, m11: y, m12: 0.0 }
    }
    fn rotate(angle: f64) -> Self {
        let (s, c) = angle.sin_cos();
        Self { m00: c, m01: -s, m02: 0.0, m10: s, m11: c, m12: 0.0 }
    }
    /// Returns `self` applied after `other`.
    fn mul(&self, other: &Aff) -> Aff {
        Aff {
            m00: self.m00 * other.m00 + self.m01 * other.m10,
            m01: self.m00 * other.m01 + self.m01 * other.m11,
            m02: self.m00 * other.m02 + self.m01 * other.m12 + self.m02,
            m10: self.m10 * other.m00 + self.m11 * other.m10,
            m11: self.m10 * other.m01 + self.m11 * other.m11,
            m12: self.m10 * other.m02 + self.m11 * other.m12 + self.m12,
        }
    }
    fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.m00 * x + self.m01 * y + self.m02,
            self.m10 * x + self.m11 * y + self.m12,
        )
    }
}

fn unit(dx: f64, dy: f64) -> (f64, f64) {
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0.0 {
        (1.0, 0.0)
    } else {
        (dx / len, dy / len)
    }
}

fn plane_axes(model: &SkinModel) -> ((f64, f64), (f64, f64), f64) {
    let mut u = (1.0, 0.0);
    let mut w = (0.0, 1.0);
    if let Some(fx) = &model.fader_x {
        u = unit(
            (fx.to[0] - fx.from[0]) as f64,
            (fx.to[1] - fx.from[1]) as f64,
        );
    }
    if let Some(fl) = model.faders_lr[0].as_ref().or(model.faders_lr[1].as_ref()) {
        w = unit(
            (fl.from[0] - fl.to[0]) as f64,
            (fl.from[1] - fl.to[1]) as f64,
        );
    }
    if u.0 < 0.0 {
        u = (-u.0, -u.1);
    }
    if w.1 < 0.0 {
        w = (-w.0, -w.1);
    }
    let mut f = 0.45;
    if let (Some(jl), Some(jr)) = (&model.jogs[0], &model.jogs[1]) {
        if jl.rx != 0.0 && jr.rx != 0.0 {
            f = ((jl.ry / jl.rx) as f64 + (jr.ry / jr.rx) as f64) / 2.0;
        }
    }
    (u, w, f)
}

// ---------------------------------------------------------------------------
// preview state (events + interpolation + face + button glow)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct Ease {
    cur: f64,
    tgt: f64,
}

/// Radians per jog rel tick (same as overlay.js).
const ANGLE_PER_TICK: f64 = 0.06;

#[derive(Clone)]
struct JogSpin {
    angle: f64,
    omega: f64,
    last_at: f64,
}

#[derive(Clone, Debug)]
struct ButtonGlow {
    down: bool,
    press_at: f64,
    until: f64,
}

/// Same safety net as the paws: a lost release stops glowing eventually.
fn glow_live(item: &ButtonGlow, now: f64) -> bool {
    if item.down {
        now - item.press_at <= MAX_PRESS_MS
    } else {
        now < item.until
    }
}

#[derive(Clone, Debug)]
struct LastPaw {
    name: String,
    mirror: bool,
    dx: f64,
    dy: f64,
}

pub struct PreviewState {
    knob: [[Ease; 4]; 2],
    fader: [[Ease; 1]; 2],
    xfader: Ease,
    jog: [JogSpin; 2],
    bob: BobState,
    pub paws: PawState,
    blink_until: f64,
    next_blink_at: f64,
    last_play_at: [f64; 2],
    hype_until: f64,
    last_activity: f64,
    button_glow: HashMap<String, ButtonGlow>,
    last_paw: [Option<LastPaw>; 2],
    last_frame: f64,
    rng: u64,
    face_name: &'static str,
}

impl PreviewState {
    pub fn new(mode: HeadMode) -> Self {
        let mut state = Self {
            knob: [[Ease { cur: 0.5, tgt: 0.5 }; 4]; 2],
            fader: [[Ease { cur: 1.0, tgt: 1.0 }; 1]; 2],
            xfader: Ease { cur: 0.5, tgt: 0.5 },
            jog: [
                JogSpin { angle: 0.0, omega: 0.0, last_at: -1.0 },
                JogSpin { angle: 0.0, omega: 0.0, last_at: -1.0 },
            ],
            bob: BobState::new(mode),
            paws: PawState::new([1, 0], [1, 0]),
            blink_until: 0.0,
            next_blink_at: 2500.0,
            last_play_at: [f64::NEG_INFINITY; 2],
            hype_until: 0.0,
            last_activity: f64::NEG_INFINITY,
            button_glow: HashMap::new(),
            last_paw: [None, None],
            last_frame: 0.0,
            rng: 0x1234_5678_9abc_def1,
            face_name: "face_idle",
        };
        state.next_blink_at = 2500.0 + state.random() * 3500.0;
        state
    }

    fn random(&mut self) -> f64 {
        self.rng = self.rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.rng >> 11) as f64) / ((1u64 << 53) as f64)
    }

    pub fn set_skin_maps(&mut self, model: &SkinModel) {
        self.paws.deck_on_screen = model.deck_on_screen;
        self.paws.channel_on_screen = model.channel_on_screen;
    }

    pub fn reset_paw_render(&mut self) {
        self.last_paw = [None, None];
    }

    fn deck_side(&self, deck: char) -> usize {
        match deck {
            '1' => self.paws.deck_on_screen[0],
            '2' => self.paws.deck_on_screen[1],
            _ => if deck == '2' { 0 } else { 1 },
        }
    }

    fn channel_side(&self, deck: char) -> usize {
        match deck {
            '1' => self.paws.channel_on_screen[0],
            '2' => self.paws.channel_on_screen[1],
            _ => if deck == '2' { 0 } else { 1 },
        }
    }

    fn route_value(&mut self, id: &str, raw: f64, instant: bool) {
        let v = if raw.is_finite() { js_clamp(raw, 0.0, 1.0) } else { 0.0 };
        if let Some(deck) = suffix_deck(id, "eq_hi") {
            set_ease(&mut self.knob[self.channel_side(deck)][KNOB_HI], v, instant);
        } else if let Some(deck) = suffix_deck(id, "eq_mid") {
            set_ease(&mut self.knob[self.channel_side(deck)][KNOB_MID], v, instant);
        } else if let Some(deck) = suffix_deck(id, "eq_low") {
            set_ease(&mut self.knob[self.channel_side(deck)][KNOB_LOW], v, instant);
        } else if let Some(deck) = suffix_deck(id, "filter") {
            set_ease(&mut self.knob[self.channel_side(deck)][KNOB_FILTER], v, instant);
        } else if let Some(deck) = suffix_deck(id, "vol") {
            set_ease(&mut self.fader[self.channel_side(deck)][0], v, instant);
        } else if id == "xfader" {
            set_ease(&mut self.xfader, v, instant);
        }
    }

    fn rotate_jog(&mut self, deck: char, v: f64, now: f64) {
        let side = self.deck_side(deck);
        let j = &mut self.jog[side];
        let delta = v * ANGLE_PER_TICK;
        j.angle += delta;
        if j.angle.abs() > 1_000_000.0 {
            j.angle %= std::f64::consts::PI * 2.0;
        }
        let last = if j.last_at > 0.0 { j.last_at } else { now - 16.0 };
        let dt = (now - last).max(8.0);
        let inst = delta / (dt / 1000.0);
        let inst = js_clamp(inst, -60.0, 60.0);
        j.omega = j.omega * 0.6 + inst * 0.4;
        j.last_at = now;
    }

    fn set_button_glow(&mut self, id: &str, value: f64, now: f64) {
        if !is_glow_control(id) {
            return;
        }
        let down = value >= 0.5;
        let key = id.to_owned();
        if down {
            let item = self.button_glow.entry(key).or_insert(ButtonGlow {
                down: false,
                press_at: now,
                until: f64::INFINITY,
            });
            item.press_at = now;
            item.down = true;
            item.until = f64::INFINITY;
        } else if let Some(item) = self.button_glow.get_mut(&key) {
            item.down = false;
            item.until = now.max(item.press_at + MIN_BTN_HOLD_MS);
        }
    }

    pub fn handle_message(&mut self, value: &Value, now: f64) {
        let Some(kind) = value["type"].as_str() else { return };
        match kind {
            "snapshot" => {
                self.button_glow.clear();
                if let Some(controls) = value["controls"].as_object() {
                    for (id, v) in controls {
                        let Some(v) = v.as_f64().filter(|v| v.is_finite()) else { continue };
                        self.route_value(id, v, true);
                        self.set_button_glow(id, v, now);
                        if let Some(deck) = suffix_deck(id, "play") {
                            if v >= 0.5 {
                                let idx = if deck == '2' { 1 } else { 0 };
                                self.last_play_at[idx] = now;
                            }
                        }
                    }
                }
                if let Some(audio) = value.get("audio") {
                    let active = audio["active"].as_bool() != Some(false);
                    self.bob.set_audio(active);
                }
            }
            "ev" => {
                let Some(id) = value["id"].as_str() else { return };
                let Some(event_kind) = value["kind"].as_str() else { return };
                let Some(v) = value["v"].as_f64().filter(|v| v.is_finite()) else { return };
                self.last_activity = now;
                if event_kind == "abs" {
                    self.route_value(id, v, false);
                }
                if let Some(deck) = suffix_deck(id, "jog") {
                    self.rotate_jog(deck, v, now);
                }
                if event_kind == "btn" && suffix_deck(id, "play").is_some() && v >= 0.5 {
                    if let Some(deck) = suffix_deck(id, "play") {
                        let idx = if deck == '2' { 1 } else { 0 };
                        self.last_play_at[idx] = now;
                    }
                }
                if event_kind == "btn" {
                    self.set_button_glow(id, v, now);
                }
                self.paws.apply(id, event_kind, v, now);
            }
            "beat" => {
                let bpm = value["bpm"].as_f64().unwrap_or(f64::NAN);
                let conf = value["conf"].as_f64().unwrap_or(0.0);
                let phase = value["phase"].as_f64().unwrap_or(0.0);
                self.bob.beat(bpm, conf, phase, now);
            }
            "audio" => {
                self.bob.set_audio(value["active"].as_bool() != Some(false));
            }
            _ => {}
        }
    }

    fn update_values(&mut self, dt: f64, now: f64) {
        let k = 1.0 - (-dt / 0.055).exp();
        for side in 0..2 {
            for band in 0..4 {
                let v = &mut self.knob[side][band];
                v.cur += (v.tgt - v.cur) * k;
            }
            let f = &mut self.fader[side][0];
            f.cur += (f.tgt - f.cur) * k;
        }
        self.xfader.cur += (self.xfader.tgt - self.xfader.cur) * k;
        for side in 0..2 {
            let j = &mut self.jog[side];
            if j.last_at > 0.0 && now - j.last_at > 70.0 && j.omega.abs() > 0.002 {
                j.angle += j.omega * dt * 0.22;
                j.omega *= (-dt / 0.18).exp();
                if j.omega.abs() < 0.01 {
                    j.omega = 0.0;
                }
            }
        }
    }

    pub fn update_frame(
        &mut self,
        now: f64,
        mode: HeadMode,
        idle_strength: f64,
        music_strength: f64,
        audio_active: bool,
        head: Option<&HeadSpec>,
    ) -> (f64, f64) {
        let dt = if self.last_frame == 0.0 {
            1.0 / 60.0
        } else {
            js_clamp((now - self.last_frame) / 1000.0, 0.0, 0.1)
        };
        self.last_frame = now;
        self.update_values(dt, now);
        if self.bob.mode != mode {
            self.bob.set_mode(mode, now);
        }
        self.bob.set_audio(audio_active);
        self.bob.set_strengths(idle_strength, music_strength, now, false);
        self.bob.update(now, head);
        self.face_name = self.compute_face(now);
        (self.bob.dy, self.bob.theta)
    }

    fn compute_face(&mut self, now: f64) -> &'static str {
        if now >= self.next_blink_at {
            self.blink_until = now + 120.0;
            self.next_blink_at = now + 2500.0 + self.random() * 3500.0;
        }
        if self.paws.is_scratching(now, SCRATCH_MEMORY_MS) {
            return "face_hype";
        }
        if now < self.hype_until {
            return "face_hype";
        }
        if now < self.blink_until {
            return "face_blink";
        }
        let playing = now - self.last_play_at[0] < 30_000.0 || now - self.last_play_at[1] < 30_000.0;
        if playing && now - self.last_activity > 3000.0 {
            return "face_vibe";
        }
        "face_idle"
    }
}

fn set_ease(ease: &mut Ease, value: f64, instant: bool) {
    ease.tgt = value;
    if instant {
        ease.cur = value;
    }
}

fn suffix_deck(id: &str, prefix: &str) -> Option<char> {
    let rest = id.strip_prefix(prefix)?;
    match rest {
        "_1" => Some('1'),
        "_2" => Some('2'),
        _ => None,
    }
}

/// Controls that light a sprite in the `@buttons` layer: Play/Cue buttons
/// and the 8 pads of each deck.
fn is_glow_control(id: &str) -> bool {
    match parse_control(id) {
        Some(parsed) => matches!(parsed.base.as_str(), "play" | "cue" | "pad"),
        None => false,
    }
}

/// Play/Cue and pad poses keep the previous paw when their art is absent
/// instead of falling back to jog/up.
fn holds_pose_on_missing_art(pose: &str) -> bool {
    pose == "play" || pose == "cue" || pose.starts_with("pad_")
}

// ---------------------------------------------------------------------------
// drawing
// ---------------------------------------------------------------------------

pub struct CanvasMap {
    pub scale: f32,
    pub ox: f32,
    pub oy: f32,
    pub canvas_w: f32,
    pub canvas_h: f32,
}

impl CanvasMap {
    pub fn new(rect: Rect, model: &SkinModel) -> Self {
        let cw = model.canvas[0].max(1.0);
        let ch = model.canvas[1].max(1.0);
        let scale = (rect.width() / cw).min(rect.height() / ch);
        let ox = rect.left() + (rect.width() - cw * scale) * 0.5;
        let oy = rect.top() + (rect.height() - ch * scale) * 0.5;
        Self {
            scale,
            ox,
            oy,
            canvas_w: cw,
            canvas_h: ch,
        }
    }
    pub fn p(&self, x: f64, y: f64) -> Pos2 {
        pos2(self.ox + x as f32 * self.scale, self.oy + y as f32 * self.scale)
    }
    pub fn full_rect(&self) -> Rect {
        Rect::from_min_size(
            pos2(self.ox, self.oy),
            vec2(self.canvas_w * self.scale, self.canvas_h * self.scale),
        )
    }
}

fn full_uv() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

fn add_mesh(painter: &Painter, texture: TextureId, vertices: &[(Pos2, (f32, f32))]) {
    if vertices.len() < 3 {
        return;
    }
    let mut mesh = Mesh::with_texture(texture);
    for (pos, (u, v)) in vertices {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: *pos,
            uv: pos2(*u, *v),
            color: Color32::WHITE,
        });
    }
    for i in 1..vertices.len() as u32 - 1 {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(Shape::mesh(mesh));
}

fn draw_quad(painter: &Painter, map: &CanvasMap, aff: Option<&Aff>, ax: f64, ay: f64, w: f64, h: f64, tex: &SkinTex, flip_h: bool) {
    let corners = [(ax, ay), (ax + w, ay), (ax + w, ay + h), (ax, ay + h)];
    let uvs = if flip_h {
        [(1.0, 0.0), (0.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
    } else {
        [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
    };
    let mut vertices = Vec::with_capacity(4);
    for (i, (x, y)) in corners.iter().enumerate() {
        let (cx, cy) = match aff {
            Some(aff) => aff.apply(*x, *y),
            None => (*x, *y),
        };
        vertices.push((map.p(cx, cy), uvs[i]));
    }
    add_mesh(painter, tex.handle.id(), &vertices);
}

fn draw_full(painter: &Painter, map: &CanvasMap, tex: &SkinTex) {
    painter.image(tex.handle.id(), map.full_rect(), full_uv(), Color32::WHITE);
}

fn draw_image_at(painter: &Painter, map: &CanvasMap, ax: f64, ay: f64, tex: &SkinTex, flip_h: bool) {
    draw_quad(painter, map, None, ax, ay, tex.logical[0] as f64, tex.logical[1] as f64, tex, flip_h);
}

fn draw_head_geometry(
    painter: &Painter,
    map: &CanvasMap,
    model: &SkinModel,
    images: &HashMap<String, SkinTex>,
    dy: f64,
    theta: f64,
    face_name: &str,
) {
    let can_bob = images.contains_key("cat_body")
        && model.head.as_ref().is_some_and(|h| h.pivot.is_some());
    let mut quad = vec![
        ClipVertex { x: 0.0, y: 0.0, u: 0.0, v: 0.0 },
        ClipVertex { x: map.canvas_w as f64, y: 0.0, u: 1.0, v: 0.0 },
        ClipVertex { x: map.canvas_w as f64, y: map.canvas_h as f64, u: 1.0, v: 1.0 },
        ClipVertex { x: 0.0, y: map.canvas_h as f64, u: 0.0, v: 1.0 },
    ];
    if can_bob {
        if let Some(pivot) = model.head.as_ref().and_then(|h| h.pivot) {
            let aff = Aff::translate(pivot[0] as f64, pivot[1] as f64 + dy)
                .mul(&Aff::rotate(theta))
                .mul(&Aff::translate(-(pivot[0] as f64), -(pivot[1] as f64)));
            for v in quad.iter_mut() {
                let (x, y) = aff.apply(v.x, v.y);
                v.x = x;
                v.y = y;
            }
        }
    }
    let clipped = match model.head.as_ref().and_then(|h| h.clip.as_ref()) {
        Some(clip) => clip_textured_polygon(&quad, clip),
        None => quad,
    };
    if clipped.len() < 3 {
        return;
    }
    let vertices: Vec<(Pos2, (f32, f32))> = clipped
        .iter()
        .map(|v| (map.p(v.x, v.y), (v.u as f32, v.v as f32)))
        .collect();
    if let Some(body) = images.get("cat_body") {
        add_mesh(painter, body.handle.id(), &vertices);
    }
    let face = images
        .get(face_name)
        .or_else(|| images.get("face_idle"));
    if let Some(face) = face {
        add_mesh(painter, face.handle.id(), &vertices);
    }
}

struct Plane {
    u: (f64, f64),
    w: (f64, f64),
    depth: f64,
}

impl Plane {
    fn new(model: &SkinModel) -> Self {
        let (u, w, f) = plane_axes(model);
        Self {
            u,
            w,
            depth: f.max(0.75),
        }
    }
    fn affine(&self, x: f64, y: f64) -> Aff {
        Aff {
            m00: self.u.0,
            m01: self.w.0 * self.depth,
            m02: x,
            m10: self.u.1,
            m11: self.w.1 * self.depth,
            m12: y,
        }
    }
}

impl PreviewState {
    fn draw_moving(&self, painter: &Painter, map: &CanvasMap, model: &SkinModel, images: &HashMap<String, SkinTex>) {
        if let Some(platter) = images.get("jog_platter") {
            let w = platter.logical[0] as f64;
            let h = platter.logical[1] as f64;
            for side in 0..2 {
                let Some(spec) = &model.jogs[side] else { continue };
                let angle = self.jog[side].angle;
                let aff = Aff::translate(spec.cx as f64, spec.cy as f64)
                    .mul(&Aff::rotate(spec.rot as f64 * PI / 180.0))
                    .mul(&Aff::scale(spec.rx as f64 / (w / 2.0), spec.ry as f64 / (h / 2.0)))
                    .mul(&Aff::rotate(angle));
                draw_quad(painter, map, Some(&aff), -w / 2.0, -h / 2.0, w, h, platter, false);
            }
        }
        if let Some(knob) = images.get("knob_cap") {
            let plane = Plane::new(model);
            let w = knob.logical[0] as f64;
            let h = knob.logical[1] as f64;
            for side in 0..2 {
                let Some(spec) = &model.knobs[side] else { continue };
                let r = spec.rx.map(|v| v as f64).unwrap_or(w / 2.0);
                for band in 0..4 {
                    let Some(pos) = spec.bands[band] else { continue };
                    let angle = (self.knob[side][band].cur - 0.5) * 270.0 * PI / 180.0;
                    let aff = plane
                        .affine(pos[0] as f64, pos[1] as f64)
                        .mul(&Aff::scale(r / (w / 2.0), r / (h / 2.0)))
                        .mul(&Aff::rotate(angle));
                    draw_quad(painter, map, Some(&aff), -w / 2.0, -h / 2.0, w, h, knob, false);
                }
            }
        }
        let plane = Plane::new(model);
        if let Some(fader_cap) = images.get("fader_cap") {
            let w = fader_cap.logical[0] as f64;
            let h = fader_cap.logical[1] as f64;
            for side in 0..2 {
                let Some(spec) = &model.faders_lr[side] else { continue };
                let t = js_clamp(self.fader[side][0].cur, 0.0, 1.0);
                let x = spec.from[0] as f64 + (spec.to[0] as f64 - spec.from[0] as f64) * t;
                let y = spec.from[1] as f64 + (spec.to[1] as f64 - spec.from[1] as f64) * t;
                let aff = plane.affine(x, y);
                draw_quad(painter, map, Some(&aff), -w / 2.0, -h / 2.0, w, h, fader_cap, false);
            }
        }
        if let Some(xfader) = images.get("xfader_cap") {
            if let Some(spec) = &model.fader_x {
                let w = xfader.logical[0] as f64;
                let h = xfader.logical[1] as f64;
                let t = js_clamp(self.xfader.cur, 0.0, 1.0);
                let x = spec.from[0] as f64 + (spec.to[0] as f64 - spec.from[0] as f64) * t;
                let y = spec.from[1] as f64 + (spec.to[1] as f64 - spec.from[1] as f64) * t;
                let aff = plane.affine(x, y);
                draw_quad(painter, map, Some(&aff), -w / 2.0, -h / 2.0, w, h, xfader, false);
            }
        }
    }

    fn draw_buttons(&self, painter: &Painter, map: &CanvasMap, model: &SkinModel, images: &HashMap<String, SkinTex>, now: f64) {
        if let Some(glow) = images.get("btn_glow") {
            let w = glow.logical[0] as f64;
            let h = glow.logical[1] as f64;
            for side in 0..2 {
                let Some(spec) = &model.buttons[side] else { continue };
                let deck = if model.deck_on_screen[0] == side { '1' } else { '2' };
                for (kind, pos) in [("play", spec.play), ("cue", spec.cue)] {
                    let Some(pos) = pos else { continue };
                    let key = format!("{kind}_{deck}");
                    let Some(item) = self.button_glow.get(&key) else { continue };
                    if !glow_live(item, now) {
                        continue;
                    }
                    draw_image_at(
                        painter,
                        map,
                        pos[0] as f64 - w / 2.0,
                        pos[1] as f64 - h / 2.0,
                        glow,
                        false,
                    );
                }
            }
        }
        // Pads are optional: without `pads` or `pad_glow` nothing is drawn.
        let (Some(pad_glow), Some(pads)) = (images.get("pad_glow"), model.pads.as_ref()) else {
            return;
        };
        let w = pad_glow.logical[0] as f64;
        let h = pad_glow.logical[1] as f64;
        for side in 0..2 {
            let deck = if model.deck_on_screen[0] == side { '1' } else { '2' };
            for (index, pos) in pads.pos[side].iter().enumerate() {
                let Some(pos) = pos else { continue };
                let key = format!("pad_{}_{}", deck, index + 1);
                let Some(item) = self.button_glow.get(&key) else { continue };
                if !glow_live(item, now) {
                    continue;
                }
                draw_image_at(
                    painter,
                    map,
                    pos[0] as f64 - w / 2.0,
                    pos[1] as f64 - h / 2.0,
                    pad_glow,
                    false,
                );
            }
        }
    }

    fn draw_paws(&mut self, painter: &Painter, map: &CanvasMap, model: &SkinModel, images: &HashMap<String, SkinTex>, now: f64, bob_dy: f64) {
        for side in 0..2 {
            let pose = self.paws.pose_for(side, now);
            let mut resolved: Option<(String, bool)> = resolve_paw(images, side, &pose.pose);
            let mut held_fallback = false;
            if resolved.is_none() && holds_pose_on_missing_art(&pose.pose) {
                if let Some(last) = self.last_paw[side].clone() {
                    resolved = Some((last.name.clone(), last.mirror));
                } else {
                    resolved = resolve_paw(images, side, "up");
                }
                held_fallback = true;
            }
            let Some((mut name, mut mirror)) = resolved else { continue };
            let mut dx = 0.0;
            let mut dy = 0.0;
            if held_fallback {
                if let Some(last) = &self.last_paw[side] {
                    dx = last.dx;
                    dy = last.dy;
                }
            }
            let is_knob = !held_fallback && (pose.pose == "knob_a" || pose.pose == "knob_b");
            let dedicated_name = if is_knob {
                let band = pose.offset.clone().unwrap_or_else(|| "mid".to_owned());
                Some(format!("paw_{}_knob_{}", side_name(side), band))
            } else {
                None
            };
            if let Some(dedicated) = dedicated_name {
                if images.contains_key(&dedicated) {
                    name = dedicated;
                    mirror = false;
                    if pose.pose == "knob_b" {
                        dx = 3.0;
                        dy = -2.0;
                    }
                } else if is_knob {
                    if let Some(offset) = &pose.offset {
                        if let Some(pair) = model.paw_knob_offset[side].get(offset) {
                            dx = pair[0] as f64;
                            dy = pair[1] as f64;
                        }
                    }
                }
            }
            if pose.pose == "up" {
                dy += bob_dy;
            }
            if !held_fallback {
                self.last_paw[side] = Some(LastPaw {
                    name: name.clone(),
                    mirror,
                    dx,
                    dy: dy - if pose.pose == "up" { bob_dy } else { 0.0 },
                });
            }
            let Some(tex) = images.get(&name) else { continue };
            if mirror {
                let w = tex.logical[0] as f64;
                let x = map.canvas_w as f64 - dx - w;
                draw_image_at(painter, map, x, dy, tex, true);
            } else {
                draw_image_at(painter, map, dx, dy, tex, false);
            }
        }
    }

    pub fn draw_scene(
        &mut self,
        painter: &Painter,
        rect: Rect,
        model: &SkinModel,
        images: &HashMap<String, SkinTex>,
        now: f64,
        bg_white: bool,
        bg_style: BgStyle,
        bg_dark: Color32,
        bg_light: Color32,
        bg_checker: bool,
    ) {
        let map = CanvasMap::new(rect, model);
        let clipped = painter.with_clip_rect(rect);
        // preview-only background (dark / light / checker)
        if bg_checker {
            clipped.rect_filled(rect, 0.0, bg_light);
            let cell = 16.0;
            let mut y = rect.top();
            let mut row = 0;
            while y < rect.bottom() {
                let mut x = rect.left();
                let mut col = 0;
                while x < rect.right() {
                    if (row + col) % 2 == 0 {
                        let r = Rect::from_min_max(
                            pos2(x, y),
                            pos2((x + cell).min(rect.right()), (y + cell).min(rect.bottom())),
                        );
                        clipped.rect_filled(r, 0.0, super::theme::CHECKER);
                    }
                    x += cell;
                    col += 1;
                }
                y += cell;
                row += 1;
            }
        } else {
            clipped.rect_filled(rect, 0.0, bg_dark);
        }
        if bg_white {
            let name = format!("bg_white_{}", bg_style.as_str());
            if let Some(bg) = images.get(&name) {
                draw_full(&clipped, &map, bg);
            } else {
                clipped.rect_filled(map.full_rect(), 0.0, Color32::WHITE);
            }
        }
        let layers = model.layers.clone();
        for layer in &layers {
            match layer.as_str() {
                "@moving" => self.draw_moving(&clipped, &map, model, images),
                "@face" => {
                    let face = images
                        .get(self.face_name)
                        .or_else(|| images.get("face_idle"));
                    if let Some(face) = face {
                        draw_full(&clipped, &map, face);
                    }
                }
                "@paws" => self.draw_paws(&clipped, &map, model, images, now, self.bob.dy),
                "@head" => draw_head_geometry(
                    &clipped,
                    &map,
                    model,
                    images,
                    self.bob.dy,
                    self.bob.theta,
                    self.face_name,
                ),
                "@buttons" => self.draw_buttons(&clipped, &map, model, images, now),
                other => {
                    if let Some(tex) = images.get(other) {
                        draw_full(&clipped, &map, tex);
                    }
                }
            }
        }
    }
}

fn side_name(side: usize) -> &'static str {
    if side == 0 { "L" } else { "R" }
}

fn resolve_paw(images: &HashMap<String, SkinTex>, side: usize, pose: &str) -> Option<(String, bool)> {
    let chain = asset_chain(pose);
    for name in chain {
        let asset = format!("paw_{}_{}", side_name(side), name);
        if images.contains_key(&asset) {
            return Some((asset, false));
        }
    }
    None
}

/// Static composite used for character and background thumbnails: dark tile,
/// optional white background, clipped head, desk and both up paws.
pub fn draw_composite_static(
    painter: &Painter,
    rect: Rect,
    model: &SkinModel,
    images: &HashMap<String, SkinTex>,
    bg_style: Option<BgStyle>,
) {
    let clipped = painter.with_clip_rect(rect);
    clipped.rect_filled(rect, 0.0, super::theme::DARK_PREVIEW);
    let map = CanvasMap::new(rect, model);
    if let Some(style) = bg_style {
        let name = format!("bg_white_{}", style.as_str());
        if let Some(bg) = images.get(&name) {
            draw_full(&clipped, &map, bg);
        } else {
            clipped.rect_filled(map.full_rect(), 0.0, Color32::WHITE);
        }
    }
    draw_head_geometry(&clipped, &map, model, images, 0.0, 0.0, "face_idle");
    if let Some(desk) = images.get("desk") {
        draw_full(&clipped, &map, desk);
    }
    for side in 0..2 {
        let name = format!("paw_{}_up", side_name(side));
        if let Some(paw) = images.get(&name) {
            draw_image_at(&clipped, &map, 0.0, 0.0, paw, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f64, b: f64, eps: f64) {
        assert!((a - b).abs() <= eps, "{a} vs {b}");
    }

    #[test]
    fn clip_keeps_inside_quad_and_interpolates_uv() {
        let quad = vec![
            ClipVertex { x: 0.0, y: 0.0, u: 0.0, v: 0.0 },
            ClipVertex { x: 100.0, y: 0.0, u: 1.0, v: 0.0 },
            ClipVertex { x: 100.0, y: 100.0, u: 1.0, v: 1.0 },
            ClipVertex { x: 0.0, y: 100.0, u: 0.0, v: 1.0 },
        ];
        let clip = [[0.0, 0.0], [50.0, 0.0], [50.0, 100.0], [0.0, 100.0]];
        let out = clip_textured_polygon(&quad, &clip);
        assert!(out.len() >= 3);
        for v in &out {
            assert!(v.x >= -1e-6 && v.x <= 50.0 + 1e-6);
            approx(v.u, v.x / 100.0, 1e-6);
            approx(v.v, v.y / 100.0, 1e-6);
        }
    }

    #[test]
    fn clip_rotated_quad_interpolates_uv_on_new_vertices() {
        // 45° rotated square around (50,50), clipped to right half.
        let quad = vec![
            ClipVertex { x: 50.0, y: 0.0, u: 0.0, v: 0.0 },
            ClipVertex { x: 100.0, y: 50.0, u: 1.0, v: 0.0 },
            ClipVertex { x: 50.0, y: 100.0, u: 1.0, v: 1.0 },
            ClipVertex { x: 0.0, y: 50.0, u: 0.0, v: 1.0 },
        ];
        let clip = [[30.0, 0.0], [100.0, 0.0], [100.0, 100.0], [30.0, 100.0]];
        let out = clip_textured_polygon(&quad, &clip);
        assert!(out.len() >= 4);
        for v in &out {
            assert!(v.x >= 30.0 - 1e-6);
            assert!((0.0..=1.0).contains(&v.u) && (0.0..=1.0).contains(&v.v));
        }
        let top = out
            .iter()
            .find(|v| (v.x - 30.0).abs() < 1e-4 && (v.y - 20.0).abs() < 1e-4)
            .expect("clipped vertex");
        approx(top.u, 0.0, 1e-6);
        approx(top.v, 0.4, 1e-6);
        // Bottom-left edge (0,50)->(50,100) at x=30: y=80, t=0.6 -> u=0.6, v=1.
        let bottom = out
            .iter()
            .find(|v| (v.x - 30.0).abs() < 1e-4 && (v.y - 80.0).abs() < 1e-4)
            .expect("clipped bottom vertex");
        approx(bottom.u, 0.6, 1e-6);
        approx(bottom.v, 1.0, 1e-6);
    }

    #[test]
    fn bob_matches_js_idle_and_off_milestones() {
        let head = HeadSpec {
            pivot: Some([800.0, 501.0]),
            nod_px: 6.0,
            tilt_deg: 2.5,
            clip: None,
        };
        let mut state = BobState::new(HeadMode::Idle);
        state.set_strengths(1.0, 1.0, 0.0, true);
        let mut last = (0.0, 0.0);
        for t in [0.0, 16.0, 500.0, 1000.0, 2500.0] {
            last = state.update(t, Some(&head));
        }
        assert!(last.0.abs() < 3.0 && last.1.abs() < 0.2);
        // Reference values generated from web/overlay/bob.js (idle, 100%).
        assert!((last.0 - IDLE_DY_2500).abs() < 1e-6, "dy {} vs {}", last.0, IDLE_DY_2500);
        assert!((last.1 - IDLE_THETA_2500).abs() < 1e-6, "theta {} vs {}", last.1, IDLE_THETA_2500);

        let mut off = BobState::new(HeadMode::Off);
        let mut pose = (0.0, 0.0);
        let mut idle = BobState::new(HeadMode::Idle);
        idle.set_strengths(2.0, 1.0, 0.0, true);
        for t in [0.0, 16.0, 800.0, 1600.0] {
            pose = off.update(t, Some(&head));
            idle.update(t, Some(&head));
        }
        assert!(pose.0.abs() < 0.5 && pose.1.abs() < 0.05);
        let mut limited = BobState::new(HeadMode::Idle);
        limited.set_strengths(3.0, 1.0, 0.0, true);
        for t in [0.0, 16.0, 1000.0, 2000.0] {
            let (dy, theta) = limited.update(t, Some(&head));
            assert!(dy.abs() <= 18.0 + 1e-9);
            assert!(theta.abs() <= 5.0_f64.to_radians() + 1e-9);
        }
    }

    const IDLE_DY_2500: f64 = 0.295_816_319_250_115_4;
    const IDLE_THETA_2500: f64 = -0.000_455_839_045_426_383_1;

    #[test]
    fn bob_music_pulse_matches_js_milestones() {
        let head = HeadSpec {
            pivot: Some([800.0, 501.0]),
            nod_px: 6.0,
            tilt_deg: 2.5,
            clip: None,
        };
        let mut state = BobState::new(HeadMode::Music);
        state.set_strengths(1.0, 1.5, 0.0, true);
        state.audio_active = true;
        state.beat(128.0, 0.9, 0.0, 1000.0);
        let mut last = (0.0, 0.0);
        for t in [1000.0, 1050.0, 1080.0, 1100.0] {
            last = state.update(t, Some(&head));
        }
        assert!(last.0 > 3.0, "expected strong downbeat pulse, got {}", last.0);
        assert!((last.0 - MUSIC_DY_1100).abs() < 1e-9);
        assert!((last.1 - MUSIC_THETA_1100).abs() < 1e-9);
        // Silence for > 2 s falls back to breathing, not frozen mid-nod.
        let mut quiet = BobState::new(HeadMode::Music);
        quiet.beat(128.0, 1.0, 0.0, 0.0);
        quiet.set_audio(false);
        let pose = quiet.update(5000.0, Some(&head));
        assert!(pose.0.abs() <= 18.0);
    }

    const MUSIC_DY_1100: f64 = 8.447_240_472_844_312;
    const MUSIC_THETA_1100: f64 = 0.052_215_556_297_928_14;

    #[test]
    fn paw_priority_and_hold_rules_match_js() {
        let mut paws = PawState::new([1, 0], [1, 0]);
        // Deck 1 is on screen R (side 1); play down -> pose play.
        assert_eq!(paws.apply("play_1", "btn", 1.0, 1000.0), Some(1));
        assert_eq!(paws.pose_for(1, 1000.0).pose, "play");
        // Release is held for at least 80 ms.
        paws.apply("play_1", "btn", 0.0, 1010.0);
        assert_eq!(paws.pose_for(1, 1050.0).pose, "play");
        assert_eq!(paws.pose_for(1, 1095.0).pose, "up");
        // EQ knob changes flip knob_a / knob_b after 0.02 movement.
        paws.apply("eq_hi_1", "abs", 0.5, 2000.0);
        assert_eq!(paws.pose_for(1, 2000.0).pose, "knob_a");
        paws.apply("eq_hi_1", "abs", 0.7, 2050.0);
        assert_eq!(paws.pose_for(1, 2050.0).pose, "knob_b");
        // Held button beats a recently moved axis.
        paws.apply("play_1", "btn", 1.0, 2100.0);
        assert_eq!(paws.pose_for(1, 2120.0).pose, "play");
        paws.apply("play_1", "btn", 0.0, 2110.0);
        assert_eq!(paws.pose_for(1, 2200.0).pose, "knob_b");
        // Jog touch + delta becomes scratch and isScratching reports true.
        paws.apply("jog_touch_1", "touch", 1.0, 3000.0);
        assert_eq!(paws.pose_for(1, 3000.0).pose, "jog");
        paws.apply("jog_1", "rel", 2.0, 3020.0);
        assert_eq!(paws.pose_for(1, 3020.0).pose, "scratch_a");
        assert!(paws.is_scratching(3100.0, SCRATCH_MEMORY_MS));
        assert!(!paws.is_scratching(3500.0, SCRATCH_MEMORY_MS));
        paws.apply("jog_touch_1", "touch", 0.0, 3110.0);
        assert_eq!(paws.pose_for(1, 3200.0).pose, "up");
        assert_eq!(paws.pose_for(1, 3300.0).pose, "up");
        // Deck 2 maps to screen L.
        assert_eq!(paws.apply("cue_2", "btn", 1.0, 4000.0), Some(0));
        assert_eq!(paws.pose_for(0, 4000.0).pose, "cue");
        // Channel 1 knob maps to screen R (channelOnScreen defaults to deck).
        assert_eq!(paws.apply("filter_1", "abs", 0.3, 5000.0), Some(1));
        assert_eq!(paws.pose_for(1, 5000.0).pose, "knob_a");
        assert_eq!(paws.pose_for(1, 5000.0).offset.as_deref(), Some("filter"));
        // Asset fallback chains.
        assert_eq!(asset_chain("scratch_b"), &["scratch_b", "jog", "up"]);
        assert_eq!(asset_chain("play"), &["play"]);
    }

    #[test]
    fn pad_controls_cover_eight_pads_on_both_decks() {
        let mut paws = PawState::new([1, 0], [1, 0]);
        for deck in 1..=2 {
            let side = if deck == 1 { 1 } else { 0 };
            for pad in 1..=8 {
                let id = format!("pad_{deck}_{pad}");
                let down_at = 100.0 + (deck as f64) * 1000.0 + (pad as f64) * 100.0;
                assert_eq!(paws.apply(&id, "btn", 1.0, down_at), Some(side), "{id}");
                let pose = paws.pose_for(side, down_at);
                assert_eq!(pose.pose, format!("pad_{pad}"), "{id}");
                assert_eq!(pose.control.as_deref(), Some(id.as_str()));
                // Release: the pose is held for at least 80 ms after the press.
                paws.apply(&id, "btn", 0.0, down_at + 10.0);
                assert_eq!(paws.pose_for(side, down_at + 79.0).pose, format!("pad_{pad}"));
                assert_eq!(paws.pose_for(side, down_at + 81.0).pose, "up");
            }
        }
        // Out-of-range pad ids are not controls.
        assert_eq!(paws.apply("pad_1_0", "btn", 1.0, 9000.0), None);
        assert_eq!(paws.apply("pad_1_9", "btn", 1.0, 9000.0), None);
        assert_eq!(paws.apply("pad_3_1", "btn", 1.0, 9000.0), None);
        // Pad poses deliberately have no fallback asset.
        for pad in 1..=8 {
            let pose = format!("pad_{pad}");
            let expected = [pose.as_str()];
            assert_eq!(asset_chain(&pose), &expected[..]);
        }
    }

    #[test]
    fn held_pads_fall_back_to_earlier_pad_on_release() {
        let mut paws = PawState::new([1, 0], [1, 0]);
        assert_eq!(paws.apply("pad_1_2", "btn", 1.0, 1000.0), Some(1));
        assert_eq!(paws.apply("pad_1_7", "btn", 1.0, 1100.0), Some(1));
        assert_eq!(paws.pose_for(1, 1100.0).pose, "pad_7");
        // Both pads stay held; the most recently pressed one drives the paw.
        paws.apply("pad_1_2", "btn", 1.0, 1200.0);
        assert_eq!(paws.pose_for(1, 1200.0).pose, "pad_2");
        // Releasing pad 2 keeps it visible for 80 ms, then pad 7 shows again.
        paws.apply("pad_1_2", "btn", 0.0, 1250.0);
        assert_eq!(paws.pose_for(1, 1279.0).pose, "pad_2");
        assert_eq!(paws.pose_for(1, 1281.0).pose, "pad_7");
        // Pad 7 had been held long enough, so its release lifts immediately.
        paws.apply("pad_1_7", "btn", 0.0, 1400.0);
        assert_eq!(paws.pose_for(1, 1400.0).pose, "up");
        // A quick tap of pad 8 still shows its pose for at least 80 ms.
        paws.apply("pad_1_8", "btn", 1.0, 1500.0);
        paws.apply("pad_1_8", "btn", 0.0, 1510.0);
        assert_eq!(paws.pose_for(1, 1579.0).pose, "pad_8");
        assert_eq!(paws.pose_for(1, 1581.0).pose, "up");
    }

    #[test]
    fn jog_touch_beats_held_pad() {
        let mut paws = PawState::new([1, 0], [1, 0]);
        paws.apply("pad_1_4", "btn", 1.0, 1000.0);
        assert_eq!(paws.pose_for(1, 1000.0).pose, "pad_4");
        paws.apply("jog_touch_1", "touch", 1.0, 1050.0);
        assert_eq!(paws.pose_for(1, 1050.0).pose, "jog");
        paws.apply("jog_1", "rel", 2.0, 1060.0);
        assert_eq!(paws.pose_for(1, 1060.0).pose, "scratch_a");
        // The pad is still held underneath: once the touch has been released
        // (and its 80 ms hold elapsed), the paw returns to the pad pose.
        paws.apply("jog_touch_1", "touch", 0.0, 1070.0);
        assert_eq!(paws.pose_for(1, 1129.0).pose, "jog");
        assert_eq!(paws.pose_for(1, 1131.0).pose, "pad_4");
    }

    #[test]
    fn pad_glow_lights_every_held_pad_and_snapshot_restores_it() {
        let mut state = PreviewState::new(HeadMode::Off);
        let ev = |id: &str, v: f64| serde_json::json!({"type": "ev", "id": id, "kind": "btn", "v": v});
        state.handle_message(&ev("pad_1_1", 1.0), 1000.0);
        state.handle_message(&ev("pad_1_5", 1.0), 1100.0);
        assert!(state.button_glow["pad_1_1"].down);
        assert!(state.button_glow["pad_1_5"].down);
        // Release pad 1_5 (pressed at 1100): its glow stays until 1180.
        state.handle_message(&ev("pad_1_5", 0.0), 1120.0);
        let item = &state.button_glow["pad_1_5"];
        assert!(!item.down);
        assert_eq!(item.until, 1180.0);
        assert!(state.button_glow["pad_1_1"].down);
        // Snapshot with a held pad lights it too (old glow map is replaced).
        let snapshot = serde_json::json!({"type": "snapshot", "controls": {"pad_2_3": 1.0}});
        state.handle_message(&snapshot, 2000.0);
        assert!(state.button_glow["pad_2_3"].down);
        assert!(!state.button_glow.contains_key("pad_1_5"));
        // Other controls never create a glow entry.
        state.handle_message(&ev("eq_hi_1", 1.0), 2010.0);
        assert!(!state.button_glow.contains_key("eq_hi_1"));
    }

    #[test]
    fn releasing_an_older_button_keeps_the_newer_one() {
        let mut paws = PawState::new([1, 0], [1, 0]);
        paws.apply("pad_1_2", "btn", 1.0, 1000.0);
        paws.apply("pad_1_5", "btn", 1.0, 1010.0);
        paws.apply("pad_1_2", "btn", 0.0, 1020.0);
        assert_eq!(paws.pose_for(1, 1020.0).pose, "pad_5");
        assert_eq!(paws.pose_for(1, 2000.0).pose, "pad_5");

        paws.apply("play_2", "btn", 1.0, 3000.0);
        paws.apply("cue_2", "btn", 1.0, 3010.0);
        paws.apply("play_2", "btn", 0.0, 3020.0);
        assert_eq!(paws.pose_for(0, 3020.0).pose, "cue");

        // A released touch keeps its 80 ms tail, then the newer pad shows.
        paws.apply("jog_touch_2", "touch", 1.0, 4000.0);
        paws.apply("pad_2_3", "btn", 1.0, 4010.0);
        paws.apply("jog_touch_2", "touch", 0.0, 4020.0);
        assert_eq!(paws.pose_for(0, 4079.0).pose, "jog");
        assert_eq!(paws.pose_for(0, 4081.0).pose, "pad_3");
    }

    #[test]
    fn glow_expires_after_max_press_when_release_is_lost() {
        let mut state = PreviewState::new(HeadMode::Off);
        let ev = |id: &str, v: f64| serde_json::json!({"type": "ev", "id": id, "kind": "btn", "v": v});
        state.handle_message(&ev("pad_1_1", 1.0), 1000.0);
        state.handle_message(&ev("play_2", 1.0), 1000.0);
        for id in ["pad_1_1", "play_2"] {
            assert!(glow_live(&state.button_glow[id], 1000.0 + MAX_PRESS_MS));
            assert!(!glow_live(&state.button_glow[id], 1001.0 + MAX_PRESS_MS));
        }
        // A new press relights it; a quick tap still glows for 80 ms.
        state.handle_message(&ev("pad_1_1", 1.0), 70_000.0);
        assert!(glow_live(&state.button_glow["pad_1_1"], 70_000.0));
        state.handle_message(&ev("pad_1_1", 0.0), 70_010.0);
        assert!(glow_live(&state.button_glow["pad_1_1"], 70_079.0));
        assert!(!glow_live(&state.button_glow["pad_1_1"], 70_080.0));
    }

    #[test]
    fn knob_values_reach_the_knob_drawn_at_their_skin_position() {
        // Every knob gets a unique x, so the slot the parser (and therefore
        // draw_moving) uses for a band can be looked up by position.
        let model = parse_skin_model(&serde_json::json!({
            "knobs": {
                "L": {"filter": [10, 0], "low": [11, 0], "mid": [12, 0], "hi": [13, 0]},
                "R": {"filter": [20, 0], "low": [21, 0], "mid": [22, 0], "hi": [23, 0]}
            }
        }));
        // Deck 1 is on screen R, deck 2 on screen L.
        for (deck, side, base_x) in [(1, 1usize, 20.0f32), (2, 0, 10.0)] {
            for (control, offset, value) in
                [("filter", 0.0f32, 0.1), ("eq_low", 1.0, 0.2), ("eq_mid", 2.0, 0.3), ("eq_hi", 3.0, 0.9)]
            {
                let mut state = PreviewState::new(HeadMode::Off);
                state.set_skin_maps(&model);
                let id = format!("{control}_{deck}");
                state.handle_message(
                    &serde_json::json!({"type": "ev", "id": id, "kind": "abs", "v": value}),
                    1000.0,
                );
                let bands = model.knobs[side].as_ref().expect("knobs").bands;
                let slot = bands
                    .iter()
                    .position(|p| *p == Some([base_x + offset, 0.0]))
                    .expect("band position");
                for band in 0..4 {
                    let expected = if band == slot { value } else { 0.5 };
                    assert_eq!(state.knob[side][band].tgt, expected, "{id} slot {band}");
                }
            }
        }
    }

    #[test]
    fn jog_velocity_matches_overlay_js() {
        let mut state = PreviewState::new(HeadMode::Off);
        let ev = |v: f64| serde_json::json!({"type": "ev", "id": "jog_1", "kind": "rel", "v": v});
        // First tick: delta = 0.06 rad over the assumed 16 ms.
        state.handle_message(&ev(1.0), 1000.0);
        approx(state.jog[1].angle, 0.06, 1e-12);
        approx(state.jog[1].omega, 0.4 * (0.06 / 0.016), 1e-9);
        // Next tick: -2 ticks over 20 ms, blended with the previous speed.
        state.handle_message(&ev(-2.0), 1020.0);
        approx(state.jog[1].angle, -0.06, 1e-12);
        approx(state.jog[1].omega, 0.6 * 1.5 + 0.4 * (-0.12 / 0.020), 1e-9);
        // The 60 rad/s limit applies to the speed in radians.
        let mut fast = PreviewState::new(HeadMode::Off);
        fast.handle_message(&ev(100.0), 1000.0);
        approx(fast.jog[1].omega, 0.4 * 60.0, 1e-9);
    }

    #[test]
    fn parse_skin_json_with_and_without_pads() {
        let with_pads = serde_json::json!({
            "canvas": [1600, 900],
            "pads": {
                "L": {"1": [552, 564], "8": [442, 522]},
                "R": {"1": [1096, 640], "8": [986, 598]},
                "size": [32, 18]
            }
        });
        let model = parse_skin_model(&with_pads);
        let pads = model.pads.as_ref().expect("pads present");
        assert_eq!(pads.pos[0][0], Some([552.0, 564.0]));
        assert_eq!(pads.pos[0][7], Some([442.0, 522.0]));
        assert_eq!(pads.pos[1][0], Some([1096.0, 640.0]));
        assert_eq!(pads.pos[1][7], Some([986.0, 598.0]));
        assert_eq!(pads.pos[0][1], None);
        assert_eq!(pads.size, [32.0, 18.0]);

        let without = serde_json::json!({"canvas": [1600, 900]});
        assert!(parse_skin_model(&without).pads.is_none());

        // Malformed pads must be ignored without panicking.
        for broken in [
            serde_json::json!({"pads": "nope"}),
            serde_json::json!({"pads": null}),
            serde_json::json!({"pads": []}),
        ] {
            assert!(parse_skin_model(&broken).pads.is_none());
        }
        let partial = serde_json::json!({"pads": {"L": {"1": [1, 2], "3": [0]}, "R": null, "size": [1]}});
        let model = parse_skin_model(&partial);
        let pads = model.pads.expect("partial pads");
        assert_eq!(pads.pos[0][0], Some([1.0, 2.0]));
        assert_eq!(pads.pos[0][2], None);
        assert_eq!(pads.pos[1], [None; 8]);
        assert_eq!(pads.size, [32.0, 18.0]);
    }
}
