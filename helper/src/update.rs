//! In-app updates from GitHub Releases: check, download, verify, swap the exe.
//!
//! Nothing is installed without a click. The running exe is renamed to
//! `*.exe.old` (Windows allows that), the new one takes its place, and `main`
//! starts it once the window has closed. The next start removes the old file.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_PAGE: &str = "https://github.com/renoloty/BongoDJ/releases/latest";
const ASSET_NAME: &str = "bongodj.exe";
const MAX_SIZE: u64 = 300 * 1024 * 1024;

/// `BONGODJ_UPDATE_API` is read at compile time only, to build test binaries.
const API_URL: &str = match option_env!("BONGODJ_UPDATE_API") {
    Some(url) => url,
    None => "https://api.github.com/repos/renoloty/BongoDJ/releases/latest",
};

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No connection, or GitHub answered with an error.
    Network,
    /// The repository has no published release.
    NoRelease,
    /// The release or the downloaded file is not what was announced.
    Invalid,
    /// The exe could not be written or replaced (e.g. read-only folder).
    Replace,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Downloading { version: String, progress: f32 },
    /// The new exe is in place: close the window and start this path.
    Ready(PathBuf),
    Failed(Failure),
}

#[derive(Clone)]
pub struct Updater {
    status: Arc<Mutex<Status>>,
}

impl Updater {
    pub fn new() -> Self {
        Self { status: Arc::new(Mutex::new(Status::Idle)) }
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|s| s.clone()).unwrap_or(Status::Idle)
    }

    fn set(&self, status: Status) {
        if let Ok(mut slot) = self.status.lock() {
            *slot = status;
        }
    }

    /// Look for a newer release. `quiet` (the check at startup) hides failures.
    pub fn check(&self, quiet: bool) {
        if matches!(self.status(), Status::Checking | Status::Downloading { .. } | Status::Ready(_)) {
            return;
        }
        self.set(Status::Checking);
        let this = self.clone();
        spawn("update-check", move || {
            this.set(match fetch_latest() {
                Ok(release) if is_newer(&release.version, VERSION) => Status::Available(release),
                Ok(_) => Status::UpToDate,
                Err(error) => {
                    crate::errln!("update check failed: {error:?}");
                    if quiet { Status::Idle } else { Status::Failed(error) }
                }
            });
        });
    }

    /// Download and install the release offered by `check`.
    pub fn install(&self) {
        let Status::Available(release) = self.status() else { return };
        self.set(Status::Downloading { version: release.version.clone(), progress: 0.0 });
        let this = self.clone();
        spawn("update-install", move || {
            let result = std::env::current_exe().map_err(|_| Failure::Replace).and_then(|exe| {
                let new = sibling(&exe, "new");
                let result = download(&release, &new, |progress| {
                    this.set(Status::Downloading { version: release.version.clone(), progress });
                })
                .and_then(|()| swap(&exe, &new));
                if result.is_err() {
                    let _ = fs::remove_file(&new);
                }
                result.map(|()| exe)
            });
            this.set(match result {
                Ok(exe) => Status::Ready(exe),
                Err(error) => {
                    crate::errln!("update failed: {error:?}");
                    Status::Failed(error)
                }
            });
        });
    }
}

fn spawn(name: &str, job: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name(name.into()).spawn(job);
}

/// Remove what a previous update left behind. The old process may still be
/// closing, so keep trying for a few seconds.
pub fn cleanup() {
    let Ok(exe) = std::env::current_exe() else { return };
    let _ = fs::remove_file(sibling(&exe, "new"));
    let old = sibling(&exe, "old");
    if !old.exists() {
        return;
    }
    spawn("update-cleanup", move || {
        for _ in 0..40 {
            if fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// `bongodj.exe` -> `bongodj.exe.new`
fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    exe.with_file_name(name)
}

fn parse_version(text: &str) -> Option<[u64; 3]> {
    let text = text.trim();
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        *slot = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(candidate), Some(current)) => candidate > current,
        _ => false,
    }
}

fn parse_release(value: &Value) -> Result<Release, Failure> {
    let tag = value["tag_name"].as_str().ok_or(Failure::Invalid)?;
    let version = parse_version(tag).ok_or(Failure::Invalid)?;
    let asset = value["assets"]
        .as_array()
        .and_then(|assets| assets.iter().find(|asset| asset["name"] == ASSET_NAME))
        .ok_or(Failure::Invalid)?;
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .filter(|hex| hex.len() == 64)
        .ok_or(Failure::Invalid)?;
    let size = asset["size"].as_u64().filter(|size| (1..=MAX_SIZE).contains(size));
    Ok(Release {
        version: format!("{}.{}.{}", version[0], version[1], version[2]),
        url: asset["browser_download_url"].as_str().ok_or(Failure::Invalid)?.to_owned(),
        size: size.ok_or(Failure::Invalid)?,
        sha256: sha256.to_ascii_lowercase(),
    })
}

fn agent(total: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(total))
        .user_agent(format!("BongoDJ/{VERSION}"))
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into()
}

fn network_error(error: ureq::Error) -> Failure {
    crate::errln!("update request: {error}");
    match error {
        ureq::Error::StatusCode(404) => Failure::NoRelease,
        _ => Failure::Network,
    }
}

fn fetch_latest() -> Result<Release, Failure> {
    let mut response = agent(Duration::from_secs(20))
        .get(API_URL)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(network_error)?;
    let body = response.body_mut().read_to_string().map_err(network_error)?;
    parse_release(&serde_json::from_str(&body).map_err(|_| Failure::Invalid)?)
}

fn download(release: &Release, target: &Path, progress: impl FnMut(f32)) -> Result<(), Failure> {
    let response = agent(Duration::from_secs(15 * 60))
        .get(&release.url)
        .call()
        .map_err(network_error)?;
    let mut file = File::create(target).map_err(|_| Failure::Replace)?;
    copy_verified(response.into_body().into_reader(), &mut file, release, progress)?;
    file.sync_all().map_err(|_| Failure::Replace)
}

/// Copy exactly the announced bytes and check their SHA-256.
fn copy_verified(
    reader: impl Read,
    writer: &mut impl Write,
    release: &Release,
    mut progress: impl FnMut(f32),
) -> Result<(), Failure> {
    let mut reader = reader.take(release.size + 1);
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let count = reader.read(&mut buffer).map_err(|_| Failure::Network)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        writer.write_all(&buffer[..count]).map_err(|_| Failure::Replace)?;
        done += count as u64;
        progress((done as f32 / release.size as f32).min(1.0));
    }
    let hex: String = hash.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    if done == release.size && hex == release.sha256 { Ok(()) } else { Err(Failure::Invalid) }
}

/// Put `new` in place of `exe`, restoring the original if that fails.
fn swap(exe: &Path, new: &Path) -> Result<(), Failure> {
    let old = sibling(exe, "old");
    let _ = fs::remove_file(&old);
    fs::rename(exe, &old).map_err(|_| Failure::Replace)?;
    if fs::rename(new, exe).is_err() {
        let _ = fs::rename(&old, exe);
        return Err(Failure::Replace);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release_json(tag: &str, digest: &str) -> Value {
        serde_json::json!({"tag_name": tag, "assets": [
            {"name": "notes.txt", "size": 1, "browser_download_url": "https://x/notes"},
            {"name": "bongodj.exe", "size": 3, "digest": digest, "browser_download_url": "https://x/exe"},
        ]})
    }
    // SHA-256 of "abc"
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn versions_compare_numerically() {
        assert!(is_newer("v1.0.1", "1.0.0"));
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(is_newer("2.0.0", "1.99.99"));
        for same_or_bad in ["1.0.0", "v0.9.9", "", "1.0", "1.0.0.1", "2.0.0-beta", "latest"] {
            assert!(!is_newer(same_or_bad, "1.0.0"), "{same_or_bad}");
        }
    }

    #[test]
    fn release_needs_exe_and_digest() {
        let release = parse_release(&release_json("v1.2.3", &format!("sha256:{ABC}"))).unwrap();
        assert_eq!((release.version.as_str(), release.size), ("1.2.3", 3));
        assert_eq!(release.url, "https://x/exe");
        assert_eq!(parse_release(&release_json("v1.2.3", "")), Err(Failure::Invalid));
        assert_eq!(parse_release(&release_json("nightly", &format!("sha256:{ABC}"))), Err(Failure::Invalid));
        assert_eq!(parse_release(&serde_json::json!({"tag_name": "v1.2.3", "assets": []})), Err(Failure::Invalid));
    }

    #[test]
    fn download_is_verified() {
        let release = parse_release(&release_json("v1.2.3", &format!("sha256:{ABC}"))).unwrap();
        let mut out = Vec::new();
        assert_eq!(copy_verified(&b"abc"[..], &mut out, &release, |_| {}), Ok(()));
        assert_eq!(out, b"abc");
        for bad in [&b"abd"[..], b"ab", b"abcd", b""] {
            assert_eq!(copy_verified(bad, &mut Vec::new(), &release, |_| {}), Err(Failure::Invalid));
        }
    }

    #[test]
    fn swap_replaces_and_rolls_back() {
        let dir = std::env::temp_dir().join(format!("bongodj_swap_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("bongodj.exe");
        let new = sibling(&exe, "new");
        fs::write(&exe, "one").unwrap();
        fs::write(&new, "two").unwrap();
        assert_eq!(swap(&exe, &new), Ok(()));
        assert_eq!(fs::read_to_string(&exe).unwrap(), "two");
        assert_eq!(fs::read_to_string(sibling(&exe, "old")).unwrap(), "one");
        // `new` is gone now: the current exe must survive the failed swap.
        assert_eq!(swap(&exe, &new), Err(Failure::Replace));
        assert_eq!(fs::read_to_string(&exe).unwrap(), "two");
        let _ = fs::remove_dir_all(&dir);
    }
}
