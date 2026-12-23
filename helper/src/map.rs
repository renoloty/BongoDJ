use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize)]
pub struct Event {
    #[serde(rename = "type")]
    pub event_type: String,
    pub t: f64,
    pub id: String,
    pub kind: String,
    pub v: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<[u8; 3]>,
}

impl Event {
    fn new(id: impl Into<String>, kind: &str, v: f64, raw: [u8; 3]) -> Self {
        Self { event_type: "ev".into(), t: 0.0, id: id.into(), kind: kind.into(), v,
            mode: None, shift: None, raw: Some(raw) }
    }
}

pub struct Mapper { msb: HashMap<(u8, u8), u8> }
impl Mapper {
    pub fn new() -> Self { Self { msb: HashMap::new() } }
    pub fn map(&mut self, msg: &[u8]) -> Option<Event> {
        if msg.len() < 3 { return None; }
        let (st, d1, d2) = (msg[0], msg[1], msg[2]);
        let raw = [st, d1, d2];
        let family = st & 0xf0;
        let channel = st & 0x0f;
        if family == 0x80 || family == 0x90 {
            let down = family == 0x90 && d2 > 0;
            if channel == 6 {
                let (id, kind) = match d1 { 0x41 => ("browse_push".to_string(), "btn"), 0x46 => ("load_1".to_string(), "btn"), 0x47 => ("load_2".to_string(), "btn"), _ => return None };
                return Some(Event::new(id, kind, down as u8 as f64, raw));
            }
            if channel == 4 {
                let (id, kind) = match d1 { 0x47 => ("fx_on", "btn"), 0x63 => ("fx_select", "btn"), 0x4a => ("fx_prev", "btn"), 0x4b => ("fx_next", "btn"), _ => return None };
                return Some(Event::new(id, kind, down as u8 as f64, raw));
            }
            if (7..=10).contains(&channel) {
                let shift = channel == 8 || channel == 10;
                let deck = if channel == 7 || channel == 8 { 1 } else { 2 };
                let mode = match d1 & 0x70 { 0x00 => "hotcue", 0x10 => "beatjump", 0x20 => "sampler", 0x30 => "keyboard", 0x40 => "beatloop", 0x50 => "keyshift", 0x60 => "padfx1", 0x70 => "padfx2", _ => "unknown" };
                let mut e = Event::new(format!("pad_{deck}_{}", (d1 & 7) + 1), "btn", down as u8 as f64, raw);
                e.mode = Some(mode.into()); e.shift = Some(shift); return Some(e);
            }
            let deck = match channel { 0 => 1, 1 => 2, _ => 0 };
            if deck == 0 { return None; }
            let note = if family == 0x80 { 0 } else { d2 };
            let (id, kind) = match d1 {
                0x0b => (format!("play_{deck}"), "btn"), 0x0c => (format!("cue_{deck}"), "btn"),
                0x10 => (format!("loop_in_{deck}"), "btn"), 0x11 => (format!("loop_out_{deck}"), "btn"),
                0x4d => (format!("reloop_{deck}"), "btn"), 0x3f => (format!("shift_{deck}"), "btn"),
                0x58 => (format!("sync_{deck}"), "btn"), 0x54 => (format!("cue_hp_{deck}"), "btn"),
                0x36 | 0x67 => (format!("jog_touch_{deck}"), "touch"),
                0x1b | 0x1e | 0x20 | 0x22 | 0x69 | 0x6b | 0x6d | 0x6f => (format!("padmode_{deck}"), "btn"),
                _ => return None,
            };
            return Some(Event::new(id, kind, (note > 0) as u8 as f64, raw));
        }
        if family == 0xb0 {
            if channel <= 1 {
                let deck = channel + 1;
                let id = match d1 { 0x21 => Some(format!("jog_edge_{deck}")), 0x22 | 0x23 | 0x29 => Some(format!("jog_{deck}")), _ => None };
                if let Some(id) = id { return Some(Event::new(id, "rel", d2 as f64 - 64.0, raw)); }
                let cc = if d1 >= 0x20 { d1 - 0x20 } else { d1 };
                let control = match cc { 0x00 => "tempo", 0x04 => "trim", 0x07 => "eq_hi", 0x0b => "eq_mid", 0x0f => "eq_low", 0x13 => "vol", 0x17 | 0x18 => "filter", _ => return None };
                if d1 >= 0x20 { // LSB updates the most recently received MSB for its paired controller.
                    let msb = *self.msb.get(&(channel, cc)).unwrap_or(&0);
                    return Some(Event::new(format!("{control}_{deck}"), "abs", (((msb as u16) << 7) | d2 as u16) as f64 / 16383.0, raw));
                }
                self.msb.insert((channel, d1), d2);
                return Some(Event::new(format!("{control}_{deck}"), "abs", ((d2 as u16) << 7) as f64 / 16383.0, raw));
            }
            if channel == 6 {
                if d1 == 0x40 { return Some(Event::new("browse", "rel", d2 as f64 - 64.0, raw)); }
                let (id, cc) = match d1 { 0x1f => ("xfader".to_string(), 0x1f), 0x17 => ("filter_1".to_string(), 0x17), 0x18 => ("filter_2".to_string(), 0x18), 0x0c => ("hp_mix".to_string(), 0x0c), _ => {
                    let cc = d1.wrapping_sub(0x20);
                    let name = match cc { 0x1f => "xfader", 0x17 => "filter_1", 0x18 => "filter_2", 0x0c => "hp_mix", _ => return None };
                    let msb = *self.msb.get(&(channel, cc)).unwrap_or(&0);
                    return Some(Event::new(name, "abs", (((msb as u16) << 7) | d2 as u16) as f64 / 16383.0, raw));
                } };
                self.msb.insert((channel, cc), d2);
                return Some(Event::new(id, "abs", ((d2 as u16) << 7) as f64 / 16383.0, raw));
            }
            if channel == 4 && (d1 == 0x02 || d1 == 0x22) {
                if d1 == 0x22 {
                    let msb = *self.msb.get(&(channel, 0x02)).unwrap_or(&0);
                    return Some(Event::new("fx_level", "abs", (((msb as u16) << 7) | d2 as u16) as f64 / 16383.0, raw));
                }
                self.msb.insert((channel, 0x02), d2);
                return Some(Event::new("fx_level", "abs", ((d2 as u16) << 7) as f64 / 16383.0, raw));
            }
        }
        if family == 0x90 && channel == 6 && d1 == 0x41 { return Some(Event::new("browse_push", "btn", (d2 > 0) as u8 as f64, raw)); }
        None
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn fourteen_bit() { let mut m=Mapper::new(); m.map(&[0xb0,7,64]).unwrap(); let e=m.map(&[0xb0,0x27,1]).unwrap(); assert_eq!(e.id,"eq_hi_1"); assert!((e.v-8193.0/16383.0).abs()<1e-10); }
    #[test] fn relative_center() { let mut m=Mapper::new(); assert_eq!(m.map(&[0xb0,0x22,64]).unwrap().v,0.0); assert_eq!(m.map(&[0xb0,0x22,65]).unwrap().v,1.0); }
    #[test] fn pad_mode_shift_and_index() { let mut m=Mapper::new(); let e=m.map(&[0x98,0x57,127]).unwrap(); assert_eq!(e.id,"pad_1_8"); assert_eq!(e.mode.as_deref(),Some("keyshift")); assert_eq!(e.shift,Some(true)); }
    #[test] fn note_off_is_release() { let mut m=Mapper::new(); let e=m.map(&[0x80,0x0b,127]).unwrap(); assert_eq!(e.v,0.0); }
    #[test] fn unknown_ignored() { let mut m=Mapper::new(); assert!(m.map(&[0xb0,0x55,1]).is_none()); }
}
