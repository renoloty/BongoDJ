//! Skin loading for the GUI preview: merges character `skin.json` over
//! `default` (CONTRACTS §5), resolves asset paths against embedded files or
//! `--root`, decodes PNGs on worker threads and keeps only the current skin
//! textures plus the small thumbnail set.

use super::preview::{SkinModel, parse_skin_model};
use crate::state::Skin;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Clone)]
pub enum AssetSource {
    Embedded,
    Disk(PathBuf),
}

impl AssetSource {
    pub fn read(&self, relative: &str) -> Option<Vec<u8>> {
        match self {
            AssetSource::Embedded => crate::server::embedded_file(relative).map(|bytes| bytes.to_vec()),
            AssetSource::Disk(root) => std::fs::read(root.join(relative)).ok(),
        }
    }
}

pub const FULL_CANVAS: &[&str] = &[
    "bg_white_card",
    "bg_white_sticker",
    "deck_base",
    "cat_body",
    "desk",
    "face_idle",
    "face_blink",
    "face_vibe",
    "face_hype",
];

pub const MOVING: &[&str] = &[
    "jog_platter",
    "knob_cap",
    "fader_cap",
    "xfader_cap",
    "btn_glow",
    "pad_glow",
];

pub const PAW_SIDES: &[&str] = &["L", "R"];

pub const PAW_POSES: &[&str] = &[
    "up",
    "jog",
    "play",
    "cue",
    "scratch_a",
    "scratch_b",
    "knob_a",
    "knob_b",
    "knob_filter",
    "knob_low",
    "knob_mid",
    "knob_hi",
    "fader",
    "xfader",
    // WP14: one pose per pad (CONTRACTS §8); optional like the others.
    "pad_1",
    "pad_2",
    "pad_3",
    "pad_4",
    "pad_5",
    "pad_6",
    "pad_7",
    "pad_8",
];

pub fn known_asset_names() -> Vec<String> {
    let mut out: Vec<String> = FULL_CANVAS.iter().map(|s| s.to_string()).collect();
    out.extend(MOVING.iter().map(|s| s.to_string()));
    for side in PAW_SIDES {
        for pose in PAW_POSES {
            out.push(format!("paw_{side}_{pose}"));
        }
    }
    out
}

fn asset_names(raw: &Value) -> Vec<String> {
    let mut out = known_asset_names();
    let mut seen: HashSet<String> = out.iter().cloned().collect();
    if let Some(files) = raw.get("files").and_then(Value::as_array) {
        for file in files {
            if let Some(name) = file.as_str() {
                if !name.is_empty() && seen.insert(name.to_owned()) {
                    out.push(name.to_owned());
                }
            }
        }
    }
    out
}

/// Resolve `(asset name, relative path)` pairs according to CONTRACTS §5:
/// a child with `extends: default` serves listed `files` from its own folder
/// and inherits every other image from `skins/default/`.
pub fn asset_entries(skin_name: &str, raw: &Value) -> Vec<(String, String)> {
    let inherited = raw.get("extends").and_then(Value::as_str) == Some("default");
    let child_files: Option<Vec<String>> = raw.get("files").and_then(Value::as_array).map(|files| {
        files
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_owned()))
            .collect()
    });
    asset_names(raw)
        .into_iter()
        .map(|name| {
            let from_child = !inherited
                || child_files.is_none()
                || child_files
                    .as_ref()
                    .is_some_and(|files| files.iter().any(|f| f == &name));
            let dir = if from_child { skin_name } else { "default" };
            let path = format!("skins/{dir}/{name}.png");
            (name, path)
        })
        .collect()
}

fn default_skin_json() -> Value {
    Value::Object(serde_json::Map::new())
}

fn read_skin_json(source: &AssetSource, skin_name: &str) -> Option<Value> {
    let bytes = source.read(&format!("skins/{skin_name}/skin.json"))?;
    serde_json::from_slice(&bytes).ok()
}

/// Load and merge a skin JSON, mirroring `BongoAssets.mergeSkin`.
fn load_skin_descriptor(source: &AssetSource, skin_name: &str) -> Option<(Value, Value)> {
    let raw = read_skin_json(source, skin_name)?;
    let merged = if skin_name != "default"
        && raw.get("extends").and_then(Value::as_str) == Some("default")
    {
        let base = read_skin_json(source, "default").unwrap_or_else(default_skin_json);
        let mut object = base.as_object().cloned().unwrap_or_default();
        if let Some(child) = raw.as_object() {
            for (key, value) in child {
                object.insert(key.clone(), value.clone());
            }
        }
        Value::Object(object)
    } else {
        raw.clone()
    };
    Some((raw, merged))
}

/// Skin art is shown at roughly half size; thumbnails are far smaller.
const PREVIEW_SCALE: f32 = 0.5;
const THUMB_SCALE: f32 = 0.25;

/// Smooth minification: the same textures are also drawn as small tiles.
fn smooth() -> TextureOptions {
    TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))
}

fn decode_premultiplied(bytes: &[u8], scale: f32) -> Option<(ColorImage, [f32; 2])> {
    let image = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (ow, oh) = image.dimensions();
    let mut raw = image.into_raw();
    // Premultiply before scaling so transparent edges never pick up black.
    for pixel in raw.chunks_exact_mut(4) {
        let a = pixel[3] as u32;
        pixel[0] = ((pixel[0] as u32 * a + 127) / 255) as u8;
        pixel[1] = ((pixel[1] as u32 * a + 127) / 255) as u8;
        pixel[2] = ((pixel[2] as u32 * a + 127) / 255) as u8;
    }
    let source = image::RgbaImage::from_raw(ow, oh, raw)?;
    let tw = ((ow as f32 * scale).round() as u32).max(1);
    let th = ((oh as f32 * scale).round() as u32).max(1);
    let resized = image::imageops::resize(&source, tw, th, image::imageops::FilterType::Lanczos3);
    let color = ColorImage::from_rgba_premultiplied([tw as usize, th as usize], resized.as_raw());
    Some((color, [ow as f32, oh as f32]))
}

pub struct DecodedImage {
    pub name: String,
    pub image: ColorImage,
    pub logical: [f32; 2],
}

pub struct SkinLoaded {
    pub token: u64,
    pub skin: Skin,
    pub model: SkinModel,
    pub images: Vec<DecodedImage>,
}

struct ThumbCharLoaded {
    pub skin: Skin,
    pub model: SkinModel,
    pub images: Vec<DecodedImage>,
}

struct ThumbsLoaded {
    pub chars: Vec<ThumbCharLoaded>,
}

fn load_skin_worker(source: AssetSource, skin: Skin, token: u64) -> Option<SkinLoaded> {
    let name = skin.as_str();
    let (raw, merged) = load_skin_descriptor(&source, name)?;
    let model = parse_skin_model(&merged);
    let mut images = Vec::new();
    for (asset_name, path) in asset_entries(name, &raw) {
        let Some(bytes) = source.read(&path) else {
            continue;
        };
        if let Some((image, logical)) = decode_premultiplied(&bytes, PREVIEW_SCALE) {
            images.push(DecodedImage {
                name: asset_name,
                image,
                logical,
            });
        }
    }
    Some(SkinLoaded {
        token,
        skin,
        model,
        images,
    })
}

fn load_thumbs_worker(source: AssetSource) -> ThumbsLoaded {
    const NEEDED: &[&str] = &["cat_body", "face_idle", "desk", "paw_L_up", "paw_R_up"];
    let mut chars = Vec::new();
    for skin in [Skin::Default, Skin::Miku, Skin::Hutao, Skin::Cheems] {
        let name = skin.as_str();
        let Some((raw, merged)) = load_skin_descriptor(&source, name) else {
            continue;
        };
        let model = parse_skin_model(&merged);
        let mut images = Vec::new();
        for (asset_name, path) in asset_entries(name, &raw) {
            if !NEEDED.contains(&asset_name.as_str()) {
                continue;
            }
            let Some(bytes) = source.read(&path) else {
                continue;
            };
            if let Some((image, logical)) = decode_premultiplied(&bytes, THUMB_SCALE) {
                images.push(DecodedImage {
                    name: asset_name,
                    image,
                    logical,
                });
            }
        }
        chars.push(ThumbCharLoaded {
            skin,
            model,
            images,
        });
    }
    ThumbsLoaded { chars }
}

// ---------------------------------------------------------------------------
// texture maps kept on the UI thread
// ---------------------------------------------------------------------------

pub struct SkinTex {
    pub handle: TextureHandle,
    pub logical: [f32; 2],
}

pub struct SkinTextures {
    pub skin: Skin,
    pub model: SkinModel,
    pub images: HashMap<String, SkinTex>,
}

pub struct ThumbTextures {
    pub model: SkinModel,
    pub images: HashMap<String, SkinTex>,
}

pub struct SkinManager {
    source: AssetSource,
    tx_skin: Sender<SkinLoaded>,
    rx_skin: Receiver<SkinLoaded>,
    tx_thumbs: Sender<ThumbsLoaded>,
    rx_thumbs: Receiver<ThumbsLoaded>,
    token: u64,
    target: Skin,
    current: Option<SkinTextures>,
    loading_skin: Option<Skin>,
    thumbs: HashMap<Skin, ThumbTextures>,
    thumbs_done: bool,
}

impl SkinManager {
    pub fn new(source: AssetSource, initial: Skin) -> Self {
        let (tx_skin, rx_skin) = mpsc::channel();
        let (tx_thumbs, rx_thumbs) = mpsc::channel();
        let manager = Self {
            source,
            tx_skin,
            rx_skin,
            tx_thumbs,
            rx_thumbs,
            token: 0,
            target: initial,
            current: None,
            loading_skin: None,
            thumbs: HashMap::new(),
            thumbs_done: false,
        };
        let thumbs_source = manager.source.clone();
        let tx = manager.tx_thumbs.clone();
        let _ = thread::Builder::new()
            .name("gui-thumbs".into())
            .spawn(move || {
                let _ = tx.send(load_thumbs_worker(thumbs_source));
            });
        let mut manager = manager;
        manager.request_skin(initial);
        manager
    }

    pub fn request_skin(&mut self, skin: Skin) {
        if self.current.as_ref().is_some_and(|cur| cur.skin == skin) {
            // Already displaying it; cancel any in-flight replacement.
            self.token += 1;
            self.loading_skin = None;
            self.target = skin;
            return;
        }
        if self.target == skin && (self.loading_skin.is_some() || self.current.is_some()) {
            return;
        }
        self.target = skin;
        self.token += 1;
        let token = self.token;
        self.loading_skin = Some(skin);
        let source = self.source.clone();
        let tx = self.tx_skin.clone();
        let _ = thread::Builder::new()
            .name("gui-skin".into())
            .spawn(move || {
                if let Some(loaded) = load_skin_worker(source, skin, token) {
                    let _ = tx.send(loaded);
                }
            });
    }

    pub fn target(&self) -> Skin {
        self.target
    }

    pub fn current(&self) -> Option<&SkinTextures> {
        self.current.as_ref()
    }

    pub fn thumb(&self, skin: Skin) -> Option<&ThumbTextures> {
        self.thumbs.get(&skin)
    }

    pub fn ready(&self) -> bool {
        self.current.as_ref().is_some_and(|cur| cur.skin == self.target)
            && self.thumbs_done
            && self.thumbs.contains_key(&Skin::Default)
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(loaded) = self.rx_skin.try_recv() {
            if loaded.token != self.token {
                continue; // a newer request superseded this result
            }
            let options = if loaded.model.pixelated {
                TextureOptions::NEAREST
            } else {
                smooth()
            };
            let mut images = HashMap::new();
            for decoded in loaded.images {
                let handle = ctx.load_texture(
                    format!("skin-{}-{}", loaded.skin.as_str(), decoded.name),
                    decoded.image,
                    options,
                );
                images.insert(
                    decoded.name,
                    SkinTex {
                        handle,
                        logical: decoded.logical,
                    },
                );
            }
            self.current = Some(SkinTextures {
                skin: loaded.skin,
                model: loaded.model,
                images,
            });
            self.loading_skin = None;
        }
        while let Ok(loaded) = self.rx_thumbs.try_recv() {
            for character in loaded.chars {
                let options = if character.model.pixelated {
                    TextureOptions::NEAREST
                } else {
                    smooth()
                };
                let mut images = HashMap::new();
                for decoded in character.images {
                    let handle = ctx.load_texture(
                        format!("thumb-{}-{}", character.skin.as_str(), decoded.name),
                        decoded.image,
                        options,
                    );
                    images.insert(
                        decoded.name,
                        SkinTex {
                            handle,
                            logical: decoded.logical,
                        },
                    );
                }
                self.thumbs.insert(
                    character.skin,
                    ThumbTextures {
                        model: character.model,
                        images,
                    },
                );
            }
            self.thumbs_done = true;
        }
    }
}

/// Utility for tests: parse a skin JSON value through the same model parser.
#[cfg(test)]
pub fn test_model(raw: &Value) -> SkinModel {
    parse_skin_model(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_assets_include_pad_poses_and_glow() {
        let names = known_asset_names();
        assert!(names.iter().any(|n| n == "pad_glow"));
        for side in ["L", "R"] {
            for pad in 1..=8 {
                let want = format!("paw_{side}_pad_{pad}");
                assert!(names.iter().any(|n| n == &want), "missing {want}");
            }
        }
    }

    #[test]
    fn extending_skin_resolves_pad_images_by_files() {
        let path_of = |entries: &[(String, String)], want: &str| {
            entries.iter().find(|(name, _)| name == want).map(|(_, path)| path.clone())
        };

        let without = serde_json::json!({"extends": "default", "files": ["cat_body"]});
        let entries = asset_entries("miku", &without);
        for name in ["pad_glow", "paw_L_pad_1", "paw_R_pad_8"] {
            assert_eq!(path_of(&entries, name), Some(format!("skins/default/{name}.png")));
        }

        let with = serde_json::json!({
            "extends": "default",
            "files": ["cat_body", "pad_glow", "paw_L_pad_1", "paw_R_pad_8"]
        });
        let entries = asset_entries("miku", &with);
        for name in ["pad_glow", "paw_L_pad_1", "paw_R_pad_8"] {
            assert_eq!(path_of(&entries, name), Some(format!("skins/miku/{name}.png")));
        }
        assert_eq!(
            path_of(&entries, "paw_L_pad_2"),
            Some("skins/default/paw_L_pad_2.png".to_owned())
        );
    }

    #[test]
    fn skin_without_pad_art_still_loads() {
        let root = std::env::temp_dir().join(format!("bongodj-nopad-{}", std::process::id()));
        let dir = root.join("skins").join("default");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("skin.json"), br#"{"canvas":[1600,900]}"#).unwrap();
        image::RgbaImage::new(4, 4).save(dir.join("deck_base.png")).unwrap();

        let loaded = load_skin_worker(AssetSource::Disk(root.clone()), Skin::Default, 1);
        let _ = std::fs::remove_dir_all(&root);
        let names: Vec<String> = loaded.expect("skin loads").images.into_iter().map(|i| i.name).collect();
        assert_eq!(names, ["deck_base"]);
    }

    #[test]
    fn asset_entries_handle_skin_with_and_without_pads() {
        let without: Value = serde_json::json!({"canvas": [1600, 900]});
        let entries = asset_entries("default", &without);
        assert!(entries.iter().any(|(name, path)| name == "pad_glow" && path == "skins/default/pad_glow.png"));
        assert!(entries.iter().any(|(name, path)| name == "paw_L_pad_3" && path == "skins/default/paw_L_pad_3.png"));

        let with: Value = serde_json::json!({
            "canvas": [1600, 900],
            "pads": {"L": {"1": [552, 564]}, "R": {"8": [986, 598]}, "size": [32, 18]}
        });
        let entries = asset_entries("miku", &with);
        assert!(entries.iter().any(|(name, _)| name == "paw_R_pad_8"));
        let model = test_model(&with);
        let pads = model.pads.expect("pads parsed");
        assert_eq!(pads.pos[0][0], Some([552.0, 564.0]));
        assert_eq!(pads.pos[1][7], Some([986.0, 598.0]));
        assert!(test_model(&without).pads.is_none());
    }
}
