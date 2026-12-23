use crate::state::{HeadMode, Hub};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SizedSample, Stream, StreamConfig};
use serde_json::json;
use std::collections::VecDeque;
use std::error::Error;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const FPS: usize = 100; // one 10 ms onset-envelope frame
const HISTORY: usize = FPS * 10;
const TEMPO_WINDOW: usize = FPS * 8;
const MIN_HISTORY: usize = FPS * 4;
const MIN_LAG: usize = FPS * 60 / 200; // 200 BPM
const MAX_LAG: usize = FPS; // 60 BPM
const AGC_FRAMES: usize = FPS * 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beat {
    pub bpm: f64,
    pub conf: f64,
    pub phase: u8,
}

#[derive(Clone, Copy, Default)]
struct EnvelopeFrame {
    novelty: f64,
    bass: f64,
}

/// AGC -> multiband log spectral flux -> 8 s tempo autocorrelation.
/// Tempo changes need a three-second winning candidate; a separate PLL emits
/// an even clock rather than turning every isolated onset into a beat.
pub struct BeatDetector {
    sample_rate: u32,
    frame_size: usize,
    fft_size: usize,
    partial: Vec<f32>,
    agc_energy: VecDeque<f64>,
    agc_sum: f64,
    previous_spectrum: Vec<f64>,
    raw_flux: VecDeque<f64>,
    raw_sum: f64,
    frames: VecDeque<EnvelopeFrame>,
    frame_index: u64,
    last_estimate: u64,
    bpm: Option<f64>,
    confidence: f64,
    candidate_bpm: Option<f64>,
    candidate_since: Option<u64>,
    stable_for: u64,
    next_beat: Option<f64>,
    phase: u8,
    bar_bass: [f64; 4],
    silent_frames: usize,
}

impl BeatDetector {
    pub fn new(sample_rate: u32) -> Self {
        let frame_size = (sample_rate as usize / FPS).max(1);
        // Zero padding gives useful resolution below 150 Hz even at 48 kHz.
        let fft_size = (frame_size * 4).next_power_of_two().max(256);
        Self {
            sample_rate,
            frame_size,
            fft_size,
            partial: Vec::with_capacity(frame_size),
            agc_energy: VecDeque::with_capacity(AGC_FRAMES),
            agc_sum: 0.0,
            previous_spectrum: vec![0.0; fft_size / 2 + 1],
            raw_flux: VecDeque::with_capacity(FPS),
            raw_sum: 0.0,
            frames: VecDeque::with_capacity(HISTORY),
            frame_index: 0,
            last_estimate: 0,
            bpm: None,
            confidence: 0.0,
            candidate_bpm: None,
            candidate_since: None,
            stable_for: 0,
            next_beat: None,
            phase: 0,
            bar_bass: [0.0; 4],
            silent_frames: 0,
        }
    }

    pub fn bpm(&self) -> Option<f64> { self.bpm }
    pub fn confidence(&self) -> f64 { self.confidence }
    pub fn current_phase(&self) -> u8 { self.phase }

    pub fn feed(&mut self, samples: &[f32], out: &mut Vec<Beat>) {
        for &sample in samples {
            self.partial.push(sample);
            if self.partial.len() == self.frame_size {
                let frame = std::mem::replace(&mut self.partial, Vec::with_capacity(self.frame_size));
                self.push_frame(&frame, out);
            }
        }
    }

    fn push_frame(&mut self, samples: &[f32], out: &mut Vec<Beat>) {
        let energy = samples.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / samples.len().max(1) as f64;
        self.silent_frames = if energy < 1e-10 { self.silent_frames + 1 } else { 0 };
        self.agc_sum += energy;
        self.agc_energy.push_back(energy);
        if self.agc_energy.len() > AGC_FRAMES {
            if let Some(old) = self.agc_energy.pop_front() { self.agc_sum -= old; }
        }
        let agc_rms = (self.agc_sum / self.agc_energy.len().max(1) as f64).sqrt();
        let gain = if agc_rms > 1e-5 { (0.055 / agc_rms).clamp(0.2, 60.0) } else { 1.0 };

        let (bass_flux, other_flux) = self.spectral_flux(samples, gain);
        let raw_flux = bass_flux * 0.68 + other_flux * 0.32;
        self.raw_sum += raw_flux;
        self.raw_flux.push_back(raw_flux);
        if self.raw_flux.len() > FPS {
            if let Some(old) = self.raw_flux.pop_front() { self.raw_sum -= old; }
        }
        let flux_mean = self.raw_sum / self.raw_flux.len().max(1) as f64;
        let novelty = if self.raw_flux.len() < 8 { 0.0 } else { (raw_flux - flux_mean).max(0.0) };
        let bass = if self.raw_flux.len() < 8 { 0.0 } else { (bass_flux - flux_mean * 0.68).max(0.0) };
        self.frames.push_back(EnvelopeFrame { novelty, bass });
        if self.frames.len() > HISTORY { self.frames.pop_front(); }
        self.frame_index += 1;

        if self.frames.len() >= MIN_HISTORY && self.frame_index - self.last_estimate >= FPS as u64 / 2 {
            self.estimate_tempo();
            self.last_estimate = self.frame_index;
        }
        if self.silent_frames > FPS * 2 {
            self.bpm = None;
            self.confidence = 0.0;
            self.candidate_bpm = None;
            self.candidate_since = None;
            self.next_beat = None;
            self.stable_for = 0;
            return;
        }
        self.advance_clock(out);
    }

    fn spectral_flux(&mut self, samples: &[f32], gain: f64) -> (f64, f64) {
        let n = self.fft_size;
        let mut real = vec![0.0f64; n];
        let mut imag = vec![0.0f64; n];
        for (i, &sample) in samples.iter().enumerate() {
            let window = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / samples.len().max(2) as f64).cos();
            real[i] = sample as f64 * gain * window;
        }
        fft(&mut real, &mut imag);
        let mut bass = 0.0;
        let mut other = 0.0;
        let mut other_weight = 0.0;
        for bin in 1..=n / 2 {
            let frequency = bin as f64 * self.sample_rate as f64 / n as f64;
            if frequency > 8000.0 { break; }
            let magnitude = (real[bin].powi(2) + imag[bin].powi(2)).sqrt() / n as f64;
            let compressed = (1.0 + magnitude * 180.0).ln();
            let flux = (compressed - self.previous_spectrum[bin]).max(0.0);
            self.previous_spectrum[bin] = compressed;
            if frequency < 150.0 {
                bass += flux;
            } else {
                let weight = if frequency < 2500.0 { 1.0 } else { 0.55 };
                other += flux * weight;
                other_weight += weight;
            }
        }
        (bass / 6.0, if other_weight > 0.0 { other / other_weight * 8.0 } else { 0.0 })
    }

    fn correlation(&self, centered: &[f64], lag: usize, variance: f64) -> f64 {
        let n = centered.len();
        if lag == 0 || lag >= n - 2 || variance < 1e-12 { return 0.0; }
        let mut value = 0.0;
        for i in lag..n { value += centered[i] * centered[i - lag]; }
        (value * n as f64 / ((n - lag) as f64 * variance)).clamp(-1.0, 1.0)
    }

    fn estimate_tempo(&mut self) {
        let n = self.frames.len().min(TEMPO_WINDOW);
        if n <= MAX_LAG + 2 { return; }
        let start = self.frames.len() - n;
        let mean = self.frames.iter().skip(start).map(|f| f.novelty).sum::<f64>() / n as f64;
        let centered: Vec<f64> = self.frames.iter().skip(start).map(|f| f.novelty - mean).collect();
        let variance = centered.iter().map(|v| v * v).sum::<f64>();
        if variance < 1e-9 {
            self.confidence = 0.0;
            return;
        }

        let mut correlations = vec![0.0f64; MAX_LAG + 2];
        let mut scores = vec![f64::NEG_INFINITY; MAX_LAG + 2];
        let mut background = 0.0;
        for lag in MIN_LAG..=MAX_LAG {
            let raw = self.correlation(&centered, lag, variance);
            correlations[lag] = raw;
            background += raw.max(0.0);
            let half = self.correlation(&centered, lag * 2, variance);
            let double = self.correlation(&centered, lag / 2, variance);
            let sesqui = self.correlation(&centered, lag * 3 / 2, variance);
            let combined = raw * 0.64 + half.max(0.0) * 0.13 + double.max(0.0) * 0.10 + sesqui.max(0.0) * 0.13;
            let bpm = FPS as f64 * 60.0 / lag as f64;
            let prior = (-0.5 * (bpm / 120.0).log2().powi(2)).exp();
            scores[lag] = combined * (0.35 + 0.65 * prior);
        }
        background /= (MAX_LAG - MIN_LAG + 1) as f64;
        let mut best_lag = MIN_LAG;
        for lag in MIN_LAG + 1..=MAX_LAG {
            if scores[lag] > scores[best_lag] { best_lag = lag; }
        }
        let best_raw = correlations[best_lag];
        if best_raw < 0.055 || scores[best_lag] < 0.025 {
            self.confidence = 0.0;
            return;
        }
        // Sub-frame interpolation removes the 100–200 BPM lag quantisation.
        let left = scores[best_lag - 1];
        let right = scores[best_lag + 1];
        let denominator = left - 2.0 * scores[best_lag] + right;
        let offset = if denominator.abs() > 1e-9 {
            (0.5 * (left - right) / denominator).clamp(-0.5, 0.5)
        } else { 0.0 };
        let candidate = (FPS as f64 * 60.0 / (best_lag as f64 + offset)).clamp(60.0, 200.0);
        let prominence = ((best_raw - background) / (best_raw.abs() + background + 0.04)).clamp(0.0, 1.0);
        let peak_conf = ((best_raw - 0.045) / 0.28).clamp(0.0, 1.0) * (0.55 + 0.45 * prominence);

        match self.bpm {
            None => {
                self.bpm = Some(candidate);
                self.stable_for = 0;
                self.candidate_bpm = None;
                self.candidate_since = None;
                self.reset_clock();
            }
            Some(current) if (candidate - current).abs() <= 1.5 => {
                self.bpm = Some(current * 0.85 + candidate * 0.15);
                self.stable_for = self.stable_for.saturating_add(FPS as u64 / 2);
                self.candidate_bpm = None;
                self.candidate_since = None;
            }
            Some(current) => {
                let ratio = candidate / current;
                let harmonic_jump = [0.5, 2.0 / 3.0, 1.5, 2.0].iter()
                    .any(|target| (ratio - target).abs() / target < 0.035);
                if harmonic_jump {
                    // The same kick pattern also correlates at half, double and
                    // 3/2 tempo. Keep the established musical clock on aliases.
                    self.bpm = Some(current);
                    self.stable_for = self.stable_for.saturating_add(FPS as u64 / 2);
                    self.candidate_bpm = None;
                    self.candidate_since = None;
                } else if self.candidate_bpm.is_some_and(|v| (v - candidate).abs() <= 2.0) {
                    let since = self.candidate_since.unwrap_or(self.frame_index);
                    if self.frame_index - since >= FPS as u64 * 3 {
                        self.bpm = Some(candidate);
                        self.stable_for = 0;
                        self.candidate_bpm = None;
                        self.candidate_since = None;
                    } else {
                        self.bpm = Some(current);
                    }
                } else {
                    self.candidate_bpm = Some(candidate);
                    self.candidate_since = Some(self.frame_index);
                    self.bpm = Some(current);
                }
            }
        }
        let stability = 0.72 + 0.28 * (self.stable_for as f64 / (FPS * 3) as f64).min(1.0);
        self.confidence = (peak_conf * stability).clamp(0.0, 1.0);
    }

    fn reset_clock(&mut self) {
        let Some(bpm) = self.bpm else { self.next_beat = None; return };
        let interval = FPS as f64 * 60.0 / bpm;
        let recent = (interval.ceil() as usize).min(self.frames.len());
        let start = self.frames.len() - recent;
        let mut strongest = self.frame_index.saturating_sub(1);
        let mut strength = -1.0f64;
        for (i, frame) in self.frames.iter().enumerate().skip(start) {
            let value = frame.novelty + frame.bass * 0.5;
            if value > strength {
                strength = value;
                strongest = self.frame_index - self.frames.len() as u64 + i as u64;
            }
        }
        let mut next = strongest as f64 + interval;
        while next <= self.frame_index as f64 { next += interval; }
        self.next_beat = Some(next);
        self.phase = 0;
        self.bar_bass = [0.0; 4];
    }

    fn advance_clock(&mut self, out: &mut Vec<Beat>) {
        let Some(bpm) = self.bpm else { return };
        if self.next_beat.is_none() { self.reset_clock(); }
        let interval = FPS as f64 * 60.0 / bpm;
        let now = self.frame_index as f64;
        let Some(mut next) = self.next_beat else { return };
        if now < next { return; }

        // A small correction toward a nearby onset locks phase without letting
        // an isolated extra onset create an extra beat.
        let search = (interval * 0.16).ceil() as usize;
        let start = self.frames.len().saturating_sub(search + 1);
        let mut onset_at = None;
        let mut onset_strength = 0.0;
        for (i, frame) in self.frames.iter().enumerate().skip(start) {
            let index = self.frame_index - self.frames.len() as u64 + i as u64;
            let strength = frame.novelty + frame.bass * 0.35;
            if (index as f64 - next).abs() <= interval * 0.18 && strength > onset_strength {
                onset_at = Some(index as f64);
                onset_strength = strength;
            }
        }
        if let Some(onset) = onset_at { next = next * 0.82 + onset * 0.18; }

        let current_bass = self.frames.back().map(|f| f.bass).unwrap_or(0.0);
        while now >= next {
            self.bar_bass[self.phase as usize] = self.bar_bass[self.phase as usize].max(current_bass);
            out.push(Beat { bpm, conf: self.confidence, phase: self.phase });
            if self.phase == 3 {
                let mut downbeat = 0usize;
                for i in 1..4 {
                    if self.bar_bass[i] > self.bar_bass[downbeat] { downbeat = i; }
                }
                self.phase = ((downbeat + 1) % 4) as u8;
                self.bar_bass = [0.0; 4];
            } else {
                self.phase = (self.phase + 1) % 4;
            }
            next += interval;
        }
        self.next_beat = Some(next);
    }
}

fn fft(real: &mut [f64], imag: &mut [f64]) {
    let n = real.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 { j ^= bit; bit >>= 1; }
        j ^= bit;
        if i < j {
            real.swap(i, j);
            imag.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * std::f64::consts::PI / len as f64;
        let wlen = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let mut w = (1.0f64, 0.0f64);
            for i in 0..len / 2 {
                let even = start + i;
                let odd = even + len / 2;
                let tr = real[odd] * w.0 - imag[odd] * w.1;
                let ti = real[odd] * w.1 + imag[odd] * w.0;
                real[odd] = real[even] - tr;
                imag[odd] = imag[even] - ti;
                real[even] += tr;
                imag[even] += ti;
                let next = (w.0 * wlen.0 - w.1 * wlen.1, w.0 * wlen.1 + w.1 * wlen.0);
                w = next;
            }
        }
        len *= 2;
    }
}

struct AudioChunk {
    samples: Vec<f32>,
    rms: f32,
}

enum AudioMessage {
    Chunk(AudioChunk),
    Error(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AudioKind {
    Loopback,
    Input,
}

impl AudioKind {
    fn as_str(self) -> &'static str {
        match self { AudioKind::Loopback => "loopback", AudioKind::Input => "input" }
    }
}

struct OpenedStream {
    _stream: Stream,
    name: String,
    kind: AudioKind,
    detector: BeatDetector,
}

fn output_devices() -> Vec<(Device, String)> {
    let host = cpal::default_host();
    let Ok(devices) = host.devices() else { return Vec::new() };
    devices.filter_map(|device| {
        if device.default_output_config().is_err() { return None; }
        device.name().ok().map(|name| (device, name))
    }).collect()
}

fn input_devices() -> Vec<(Device, String)> {
    let host = cpal::default_host();
    let Ok(devices) = host.input_devices() else { return Vec::new() };
    devices.filter_map(|device| {
        if device.default_input_config().is_err() { return None; }
        device.name().ok().map(|name| (device, name))
    }).collect()
}

pub fn list_output_devices() -> Vec<String> {
    output_devices().into_iter().map(|(_, name)| name).collect()
}

pub fn list_input_devices() -> Vec<String> {
    input_devices().into_iter().map(|(_, name)| name).collect()
}

fn choose_output(filter: &str) -> Result<(Device, String), String> {
    let devices = output_devices();
    let needle = filter.trim().to_lowercase();
    if !needle.is_empty() {
        return devices.into_iter().find(|(_, name)| name.to_lowercase().contains(&needle))
            .ok_or_else(|| format!("no output device matching '{filter}'"));
    }
    if let Some(found) = devices.iter().find(|(_, name)| name.to_lowercase().contains("ddj-flx4")) {
        return Ok((found.0.clone(), found.1.clone()));
    }
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or_else(|| "no default output device".to_owned())?;
    let name = device.name().map_err(|e| e.to_string())?;
    Ok((device, name))
}

fn choose_input(filter: &str) -> Result<(Device, String), String> {
    let devices = input_devices();
    let needle = filter.trim().to_lowercase();
    if !needle.is_empty() {
        return devices.into_iter().find(|(_, name)| name.to_lowercase().contains(&needle))
            .ok_or_else(|| format!("no input device matching '{filter}'"));
    }
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or_else(|| "no default input device".to_owned())?;
    let name = device.name().map_err(|e| e.to_string())?;
    Ok((device, name))
}

fn build_typed_stream<T>(
    device: &Device,
    config: &StreamConfig,
    sender: &Sender<AudioMessage>,
    recorder: Option<Arc<Mutex<WavRecorder>>>,
    convert: fn(T) -> f32,
) -> Result<Stream, String>
where
    T: SizedSample + Copy + Send + 'static,
{
    let channels = config.channels.max(1) as usize;
    let tx = sender.clone();
    let err_tx = sender.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            let frames = data.len() / channels;
            if frames == 0 { return; }
            let mut samples = Vec::with_capacity(frames);
            let mut square_sum = 0.0f32;
            for frame in data.chunks_exact(channels) {
                let mut mono = 0.0;
                for &value in frame { mono += convert(value); }
                mono /= channels as f32;
                square_sum += mono * mono;
                samples.push(mono); // exact downmixed, pre-filter detector input
            }
            if let Some(recorder) = &recorder {
                if let Ok(mut writer) = recorder.lock() { let _ = writer.write_samples(&samples); }
            }
            let rms = (square_sum / frames as f32).sqrt();
            if tx.send(AudioMessage::Chunk(AudioChunk { samples, rms })).is_err() { return; }
        },
        move |error| { let _ = err_tx.send(AudioMessage::Error(error.to_string())); },
        None,
    ).map_err(|e| e.to_string())
}

fn open_stream(filter: &str, sender: &Sender<AudioMessage>, record_path: Option<&Path>) -> Result<OpenedStream, String> {
    let (kind, input_filter) = match filter.strip_prefix("in:") {
        Some(value) => (AudioKind::Input, value),
        None => (AudioKind::Loopback, filter),
    };
    let (device, name) = match kind {
        AudioKind::Loopback => choose_output(input_filter)?,
        AudioKind::Input => choose_input(input_filter)?,
    };
    let supported = match kind {
        AudioKind::Loopback => device.default_output_config(),
        AudioKind::Input => device.default_input_config(),
    }.map_err(|e| format!("{name}: {e}"))?;
    let sample_format = supported.sample_format();
    let config = supported.config();
    let recorder = match record_path {
        Some(path) => Some(Arc::new(Mutex::new(WavRecorder::create(path, config.sample_rate.0).map_err(|e| e.to_string())?))),
        None => None,
    };
    let stream = match sample_format {
        cpal::SampleFormat::F32 => build_typed_stream::<f32>(&device, &config, sender, recorder.clone(), |v| v),
        cpal::SampleFormat::I16 => build_typed_stream::<i16>(&device, &config, sender, recorder.clone(), |v| v as f32 / i16::MAX as f32),
        cpal::SampleFormat::U16 => build_typed_stream::<u16>(&device, &config, sender, recorder.clone(), |v| (v as f32 - 32768.0) / 32768.0),
        other => return Err(format!("{name}: unsupported capture format {other}")),
    }?;
    stream.play().map_err(|e| format!("{name}: {e}"))?;
    let detector = BeatDetector::new(config.sample_rate.0);
    Ok(OpenedStream { _stream: stream, name, kind, detector })
}

fn publish_audio(hub: &Hub, active: bool, device: Option<&str>, level: f32, bpm: Option<f64>, kind: Option<AudioKind>, silent: bool) {
    hub.publish_value(json!({
        "type":"audio", "active":active, "device":device, "level":level,
        "bpm":bpm, "kind":kind.map(AudioKind::as_str), "silent":silent
    }));
}

/// Owns all cpal objects and all beat detection. HTTP/MIDI only read Hub state;
/// changing either setting drops/reopens the stream here on the next tick.
pub fn spawn(hub: Hub, fake_bpm: Option<f64>, record_path: Option<PathBuf>) {
    let _ = thread::Builder::new().name("audio-capture".into()).spawn(move || run(hub, fake_bpm, record_path));
}

fn run(hub: Hub, fake_bpm: Option<f64>, record_path: Option<PathBuf>) {
    let started = Instant::now();
    let (tx, rx) = mpsc::channel();
    let mut opened: Option<OpenedStream> = None;
    let mut key: Option<(HeadMode, String)> = None;
    let mut retry_at = Instant::now();
    let mut level_at = Instant::now();
    let mut fake_at = Instant::now();
    let mut fake_phase = 0u8;
    let mut level = 0.0f32;
    let mut silence_started: Option<Instant> = None;
    let mut beats = Vec::new();

    loop {
        let mode = hub.head_mode();
        let filter = hub.audio_device();
        let next_key = (mode, filter.clone());
        if key.as_ref() != Some(&next_key) {
            opened = None; // dropping the cpal stream stops capture immediately
            level = 0.0;
            silence_started = None;
            beats.clear();
            fake_at = Instant::now();
            fake_phase = 0;
            retry_at = Instant::now();
            publish_audio(&hub, false, None, 0.0, None, None, false);
            key = Some(next_key);
        }

        if mode != HeadMode::Music {
            let _ = rx.recv_timeout(Duration::from_millis(100));
            continue;
        }

        if let Some(raw_bpm) = fake_bpm {
            let bpm = raw_bpm.clamp(60.0, 200.0);
            let now = Instant::now();
            while now >= fake_at {
                hub.publish_value(json!({"type":"beat","t":started.elapsed().as_secs_f64()*1000.0,"bpm":bpm,"conf":1.0,"phase":fake_phase}));
                fake_phase = (fake_phase + 1) % 4;
                fake_at += Duration::from_secs_f64(60.0 / bpm);
            }
        } else if opened.is_none() && Instant::now() >= retry_at {
            match open_stream(&filter, &tx, record_path.as_deref()) {
                Ok(stream) => {
                    crate::errln!("Audio {} connected: {}", stream.kind.as_str(), stream.name);
                    silence_started = (stream.kind == AudioKind::Input).then(Instant::now);
                    publish_audio(&hub, true, Some(&stream.name), 0.0, None, Some(stream.kind), false);
                    opened = Some(stream);
                }
                Err(error) => {
                    crate::errln!("Audio capture failed: {error}; retrying in 3 s");
                    publish_audio(&hub, false, None, 0.0, None, None, false);
                    retry_at = Instant::now() + Duration::from_secs(3);
                }
            }
        }

        match rx.recv_timeout(Duration::from_millis(10)) {
            Ok(AudioMessage::Chunk(chunk)) => {
                level = (level * 0.65 + chunk.rms.min(1.0) * 0.35).clamp(0.0, 1.0);
                if let Some(stream) = opened.as_mut() {
                    if stream.kind == AudioKind::Input {
                        if chunk.rms >= 1e-5 { silence_started = None; }
                        else if silence_started.is_none() { silence_started = Some(Instant::now()); }
                    }
                    beats.clear();
                    stream.detector.feed(&chunk.samples, &mut beats);
                    for beat in &beats {
                        hub.publish_value(json!({"type":"beat","t":started.elapsed().as_secs_f64()*1000.0,"bpm":beat.bpm,"conf":beat.conf,"phase":beat.phase}));
                    }
                }
            }
            Ok(AudioMessage::Error(error)) => {
                crate::errln!("Audio stream error: {error}; retrying in 3 s");
                opened = None;
                level = 0.0;
                silence_started = None;
                publish_audio(&hub, false, None, 0.0, None, None, false);
                retry_at = Instant::now() + Duration::from_secs(3);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => thread::sleep(Duration::from_millis(50)),
        }

        if Instant::now() >= level_at {
            let bpm = opened.as_ref().and_then(|stream| stream.detector.bpm()).or(if fake_bpm.is_some() { fake_bpm } else { None });
            let kind = opened.as_ref().map(|stream| stream.kind);
            let silent = kind == Some(AudioKind::Input) && silence_started.is_some_and(|at| at.elapsed() >= Duration::from_secs(5));
            publish_audio(&hub, opened.is_some() || fake_bpm.is_some(), opened.as_ref().map(|s| s.name.as_str()), level, bpm, kind, silent);
            level_at = Instant::now() + Duration::from_millis(250);
        }
    }
}

struct WavRecorder {
    file: BufWriter<File>,
    sample_rate: u32,
    data_bytes: u32,
}

impl WavRecorder {
    fn create(path: &Path, sample_rate: u32) -> std::io::Result<Self> {
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
        let mut out = Self { file: BufWriter::new(File::create(path)?), sample_rate, data_bytes: 0 };
        out.write_header()?;
        Ok(out)
    }

    fn write_header(&mut self) -> std::io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(b"RIFF")?;
        self.file.write_all(&(36u32.saturating_add(self.data_bytes)).to_le_bytes())?;
        self.file.write_all(b"WAVEfmt ")?;
        self.file.write_all(&16u32.to_le_bytes())?;
        self.file.write_all(&1u16.to_le_bytes())?; // PCM
        self.file.write_all(&1u16.to_le_bytes())?; // mono
        self.file.write_all(&self.sample_rate.to_le_bytes())?;
        self.file.write_all(&(self.sample_rate * 2).to_le_bytes())?;
        self.file.write_all(&2u16.to_le_bytes())?;
        self.file.write_all(&16u16.to_le_bytes())?;
        self.file.write_all(b"data")?;
        self.file.write_all(&self.data_bytes.to_le_bytes())?;
        self.file.flush()
    }

    fn write_samples(&mut self, samples: &[f32]) -> std::io::Result<()> {
        self.file.seek(SeekFrom::End(0))?;
        for &sample in samples {
            let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            self.file.write_all(&value.to_le_bytes())?;
        }
        self.data_bytes = self.data_bytes.saturating_add((samples.len() * 2) as u32);
        // Keep the header valid even when the dev recording is ended by timeout.
        self.write_header()
    }
}

fn read_wav(path: &Path) -> Result<(u32, Vec<f32>), Box<dyn Error>> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut format = None;
    let mut data = None;
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let len = u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into()?) as usize;
        let start = offset + 8;
        let end = start.saturating_add(len).min(bytes.len());
        if id == b"fmt " && len >= 16 {
            format = Some((
                u16::from_le_bytes(bytes[start..start + 2].try_into()?),
                u16::from_le_bytes(bytes[start + 2..start + 4].try_into()?),
                u32::from_le_bytes(bytes[start + 4..start + 8].try_into()?),
                u16::from_le_bytes(bytes[start + 14..start + 16].try_into()?),
            ));
        } else if id == b"data" {
            data = Some(&bytes[start..end]);
        }
        offset = start + len + (len & 1);
    }
    let (encoding, channels, rate, bits) = format.ok_or("WAV has no fmt chunk")?;
    let data = data.ok_or("WAV has no data chunk")?;
    if encoding != 1 || bits != 16 || channels == 0 {
        return Err(format!("expected 16-bit PCM WAV, got encoding={encoding}, bits={bits}").into());
    }
    let channels = channels as usize;
    let mut samples = Vec::with_capacity(data.len() / 2 / channels);
    for frame in data.chunks_exact(channels * 2) {
        let mut mono = 0.0f32;
        for sample in frame.chunks_exact(2) {
            mono += i16::from_le_bytes(sample.try_into()?) as f32 / 32768.0;
        }
        samples.push(mono / channels as f32);
    }
    Ok((rate, samples))
}

/// Run the exact realtime detector over a PCM WAV and print half-second traces.
pub fn analyze_file(path: &Path) -> Result<(), Box<dyn Error>> {
    let (rate, samples) = read_wav(path)?;
    let duration = samples.len() as f64 / rate as f64;
    let rms = (samples.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / samples.len().max(1) as f64).sqrt();
    crate::outln!("AUDIO file={} rate={rate} duration={duration:.3}s rms={rms:.8}", path.display());
    let mut detector = BeatDetector::new(rate);
    let frame_size = (rate as usize / FPS).max(1);
    let mut beats = Vec::new();
    let mut estimates = Vec::new();
    let mut confidences = Vec::new();
    for (index, chunk) in samples.chunks(frame_size).enumerate() {
        beats.clear();
        detector.feed(chunk, &mut beats);
        let t = (index + 1) as f64 / FPS as f64;
        if let Some(bpm) = detector.bpm() {
            if t >= 6.0 {
                estimates.push(bpm);
                confidences.push(detector.confidence());
            }
        }
        if (index + 1) % (FPS / 2) == 0 {
            let beat = beats.last();
            crate::outln!("t={t:.1} bpm={} conf={:.4} phase={} beat={}",
                detector.bpm().map(|v| format!("{v:.2}")).unwrap_or_else(|| "—".into()),
                beat.map_or_else(|| detector.confidence(), |b| b.conf),
                beat.map_or_else(|| detector.current_phase(), |b| b.phase),
                if beat.is_some() { "yes" } else { "no" });
        }
    }
    estimates.sort_by(|a, b| a.total_cmp(b));
    if estimates.is_empty() {
        crate::outln!("SUMMARY median_bpm=— bpm_mad=— bpm_min=— bpm_max=— mean_conf=0.0000 samples=0");
        return Ok(());
    }
    let median = estimates[estimates.len() / 2];
    let mut deviations: Vec<f64> = estimates.iter().map(|v| (v - median).abs()).collect();
    deviations.sort_by(|a, b| a.total_cmp(b));
    let mad = deviations[deviations.len() / 2];
    let mean_conf = confidences.iter().sum::<f64>() / confidences.len().max(1) as f64;
    crate::outln!("SUMMARY median_bpm={median:.2} bpm_mad={mad:.3} bpm_min={:.2} bpm_max={:.2} mean_conf={mean_conf:.4} samples={}",
        estimates[0], estimates[estimates.len() - 1], estimates.len());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{read_wav, BeatDetector, FPS};
    use std::path::Path;

    fn synthetic(bpm: f64, seconds: usize) -> Vec<f32> {
        let rate = 12000.0;
        let interval = rate * 60.0 / bpm;
        let mut samples = Vec::with_capacity((rate * seconds as f64) as usize);
        let mut noise = 0x12345678u32;
        for i in 0..(rate as usize * seconds) {
            let time = i as f64 / rate;
            let since_beat = (i as f64 % interval) / rate;
            let volume = if time < seconds as f64 / 3.0 { 0.035 } else if time < seconds as f64 * 2.0 / 3.0 { 0.8 } else { 0.12 };
            let kick = if since_beat < 0.12 {
                (2.0 * std::f64::consts::PI * 62.0 * since_beat).sin() as f32 * (-since_beat as f32 * 24.0).exp() * volume
            } else { 0.0 };
            let since_offbeat = ((i as f64 + interval * 0.5) % interval) / rate;
            let hat = if since_offbeat < 0.018 && since_offbeat > 0.017 {
                (2.0 * std::f64::consts::PI * 4100.0 * since_offbeat).sin() as f32 * volume * 0.12
            } else { 0.0 };
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = ((noise >> 8) as f32 / 16777216.0 - 0.5) * 0.025;
            samples.push(kick + hat + hiss);
        }
        samples
    }

    #[test]
    fn detects_noisy_volume_changes_at_120_128_and_140_bpm() {
        for bpm in [120.0, 128.0, 140.0] {
            let samples = synthetic(bpm, 24);
            let mut detector = BeatDetector::new(12000);
            let mut beats = Vec::new();
            detector.feed(&samples, &mut beats);
            let measured = detector.bpm().unwrap_or(0.0);
            assert!((measured - bpm).abs() <= 2.0, "wanted {bpm}, got {measured}");
            assert!(detector.confidence() >= 0.5, "low confidence at {bpm}: {}", detector.confidence());
            assert!(!beats.is_empty(), "no beat events at {bpm} BPM");
            for pair in beats.windows(2) {
                assert!((pair[1].bpm - bpm).abs() <= 2.0, "unstable event tempo at {bpm}: {pair:?}");
            }
        }
    }

    #[test]
    fn silence_has_no_tempo_or_beats() {
        let mut detector = BeatDetector::new(12000);
        let mut beats = Vec::new();
        detector.feed(&vec![0.0; 12000 * 10], &mut beats);
        assert_eq!(detector.bpm(), None);
        assert!(beats.is_empty());
    }

    #[test]
    fn real_speakers_fixture_is_stable_after_six_seconds() {
        let path = Path::new("../fixtures/audio/real_speakers_1.wav");
        if !path.exists() { return; }
        let (rate, samples) = read_wav(path).expect("read real speaker fixture");
        let mut detector = BeatDetector::new(rate);
        let frame_size = (rate as usize / FPS).max(1);
        let mut beats = Vec::new();
        let mut bpms = Vec::new();
        for (index, chunk) in samples.chunks(frame_size).enumerate() {
            detector.feed(chunk, &mut beats);
            if (index + 1) % (FPS / 2) == 0 && (index + 1) >= FPS * 6 {
                if let Some(bpm) = detector.bpm() { bpms.push(bpm); }
            }
        }
        assert!(!bpms.is_empty(), "no tempo in non-silent real fixture");
        let min = bpms.iter().copied().fold(f64::INFINITY, f64::min);
        let max = bpms.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(max - min <= 2.0, "real fixture unstable after 6 s: {min}..{max}");
    }
}
