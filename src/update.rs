//! "Check for updates" and "Install now": only on request (button or `--check-update`), never
//! automatically. Asks GitHub for the newest release and compares its version with this build.
//! Nothing but the requests themselves is sent (no images, paths or settings).
//!
//! Installing downloads the release's setup, checks its SHA-256 against the digest GitHub lists
//! for the asset, then starts it silently for this program's folder; the setup closes TidyFrame,
//! replaces the files and starts the new version.
use sha2::Digest;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Public repository that holds only the published builds (the source repository is private).
/// Release page that the user opens to download a new version.
pub const RELEASES_PAGE: &str = "https://github.com/wikischwemler-ops/TidyFrame-releases/releases/latest";
const API: &str = "https://api.github.com/repos/wikischwemler-ops/TidyFrame-releases/releases/latest";

/// Answer of an update check.
#[derive(Debug, Clone, PartialEq)]
pub enum Check {
    /// This build is the newest (or newer).
    UpToDate { latest: String },
    /// A newer version exists; `url` is its release page, `setup` its installer (if listed).
    Newer { latest: String, url: String, setup: Option<Asset> },
}

/// The installer of a release.
#[derive(Debug, Clone, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// Lowercase hex SHA-256 as listed by GitHub ("sha256:…"), if any.
    pub sha256: Option<String>,
}

/// This build's version, e.g. "0.3.1".
pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// "v0.3.1" or "0.3.1" → (0, 3, 1). Missing parts count as 0; a suffix like "-rc1" is ignored.
fn parse(v: &str) -> Option<(u32, u32, u32)> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>());
    let major = it.next()?.ok()?;
    let minor = it.next().unwrap_or(Ok(0)).ok()?;
    let patch = it.next().unwrap_or(Ok(0)).ok()?;
    Some((major, minor, patch))
}

/// Compares the tag of the newest release with this build.
fn compare(tag: &str, url: &str, setup: Option<Asset>, mine: &str) -> Result<Check, String> {
    let latest = parse(tag).ok_or_else(|| format!("unknown version: {tag}"))?;
    let mine = parse(mine).ok_or_else(|| format!("unknown version: {mine}"))?;
    let latest_s = tag.trim().trim_start_matches(['v', 'V']).to_string();
    Ok(if latest > mine { Check::Newer { latest: latest_s, url: url.to_string(), setup } } else { Check::UpToDate { latest: latest_s } })
}

/// Asks GitHub (blocking, at most ~15 s). Run it off the GUI thread.
pub fn check() -> Result<Check, String> {
    let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(15)).build();
    let body: serde_json::Value = agent
        .get(API)
        .set("User-Agent", concat!("TidyFrame/", env!("CARGO_PKG_VERSION")))
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let tag = body["tag_name"].as_str().ok_or("no tag_name in the answer")?;
    let url = body["html_url"].as_str().unwrap_or(RELEASES_PAGE);
    compare(tag, url, setup_asset(&body), current())
}

/// The `TidyFrame-Setup-*.exe` among the release's assets.
fn setup_asset(release: &serde_json::Value) -> Option<Asset> {
    release["assets"].as_array()?.iter().find_map(|a| {
        let name = a["name"].as_str()?;
        if !(name.starts_with("TidyFrame-Setup-") && name.ends_with(".exe")) {
            return None;
        }
        Some(Asset {
            name: name.to_string(),
            url: a["browser_download_url"].as_str()?.to_string(),
            size: a["size"].as_u64().unwrap_or(0),
            sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|d| d.to_ascii_lowercase()),
        })
    })
}

/// Downloads the setup into the temp folder and checks its SHA-256. `done` counts the bytes
/// (for a progress bar). Returns the path of the checked file.
pub fn download(asset: &Asset, done: &AtomicU64) -> Result<PathBuf, String> {
    let want = asset.sha256.as_deref().ok_or("the release lists no SHA-256 for the setup; not installing")?;
    let dir = std::env::temp_dir().join("TidyFrame-update");
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let dest = dir.join(&asset.name);
    let part = dir.join(format!("{}.part", asset.name));
    let agent = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(15)).timeout_read(std::time::Duration::from_secs(60)).build();
    let resp = agent.get(&asset.url).set("User-Agent", concat!("TidyFrame/", env!("CARGO_PKG_VERSION"))).call().map_err(|e| format!("download: {e}"))?;
    let mut body = resp.into_reader();
    let mut file = std::fs::File::create(&part).map_err(|e| format!("create {}: {e}", part.display()))?;
    let mut hash = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    done.store(0, Ordering::Relaxed);
    loop {
        let n = body.read(&mut buf).map_err(|e| format!("download at {} MB: {e}", done.load(Ordering::Relaxed) >> 20))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n]).map_err(|e| format!("write {}: {e}", part.display()))?;
        done.fetch_add(n as u64, Ordering::Relaxed);
    }
    drop(file);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != want {
        let _ = std::fs::remove_file(&part);
        return Err(format!("SHA-256 mismatch ({got}); download discarded"));
    }
    std::fs::rename(&part, &dest).map_err(|e| format!("rename to {}: {e}", dest.display()))?;
    Ok(dest)
}

/// Starts the checked setup silently for the folder this program runs from. The caller then
/// quits so the setup can replace the files; the setup starts the new version when it is done.
pub fn install(setup: &Path) -> Result<(), String> {
    let mut args: Vec<String> = ["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"].map(String::from).to_vec();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        args.push(format!("/DIR={}", dir.display()));
    }
    // A GUI process has no console handles; give the setup none, so nothing has to be inherited.
    let spawned = std::process::Command::new(setup)
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match spawned {
        Ok(_) => Ok(()),
        // Starting a process directly failed on some systems ("os error 50"); the shell is the
        // second way, the same one a double click on the setup takes.
        Err(e) => shell_start(setup, &args).map_err(|s| format!("start setup: {e}; via shell: {s}")),
    }
}

/// Starts `exe` with `args` through ShellExecute ("open").
#[cfg(windows)]
fn shell_start(exe: &Path, args: &[String]) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    let w = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    let params: String = args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.clone() }).collect::<Vec<_>>().join(" ");
    let (file, params, verb) = (w(exe.as_os_str()), w(params.as_ref()), w("open".as_ref()));
    let r = unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        )
    } as isize;
    // ShellExecute returns a value > 32 on success.
    if r > 32 { Ok(()) } else { Err(format!("ShellExecute {r}")) }
}

#[cfg(not(windows))]
fn shell_start(_exe: &Path, _args: &[String]) -> Result<(), String> {
    Err("no shell fallback on this system".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse() {
        assert_eq!(parse("v0.3.1"), Some((0, 3, 1)));
        assert_eq!(parse("1.2"), Some((1, 2, 0)));
        assert_eq!(parse("v2.0.0-rc1"), Some((2, 0, 0)));
        assert_eq!(parse("latest"), None);
    }

    #[test]
    fn newer_only_when_really_newer() {
        assert_eq!(compare("v0.3.1", "u", None, "0.3.0").unwrap(), Check::Newer { latest: "0.3.1".into(), url: "u".into(), setup: None });
        assert!(matches!(compare("v0.10.0", "u", None, "0.9.9").unwrap(), Check::Newer { .. }));
        assert_eq!(compare("v0.3.1", "u", None, "0.3.1").unwrap(), Check::UpToDate { latest: "0.3.1".into() });
        assert_eq!(compare("v0.3.0", "u", None, "0.3.1").unwrap(), Check::UpToDate { latest: "0.3.0".into() });
        assert!(compare("nightly", "u", None, "0.3.1").is_err());
    }

    #[test]
    fn finds_the_setup_asset() {
        let rel = serde_json::json!({"assets": [
            {"name": "TidyFrame-0.3.0-windows-x64.zip", "browser_download_url": "z", "size": 1, "digest": "sha256:aa"},
            {"name": "TidyFrame-Setup-0.3.0.exe", "browser_download_url": "s", "size": 2, "digest": "sha256:AB12"}
        ]});
        let a = setup_asset(&rel).unwrap();
        assert_eq!((a.name.as_str(), a.url.as_str(), a.size, a.sha256.as_deref()), ("TidyFrame-Setup-0.3.0.exe", "s", 2, Some("ab12")));
        assert!(setup_asset(&serde_json::json!({"assets": []})).is_none());
    }

    /// Downloads the real setup of the latest release and checks its SHA-256 (network, ~180 MB):
    /// `cargo test real_download -- --ignored`
    #[test]
    #[ignore]
    fn real_download() {
        let body: serde_json::Value = ureq::get(API).set("User-Agent", "TidyFrame-test").call().unwrap().into_json().unwrap();
        let asset = setup_asset(&body).expect("setup asset");
        let done = AtomicU64::new(0);
        let p = download(&asset, &done).unwrap();
        assert_eq!(std::fs::metadata(&p).unwrap().len(), asset.size);
        assert_eq!(done.load(Ordering::Relaxed), asset.size);
        let mut bad = asset.clone();
        bad.sha256 = Some("00".into());
        assert!(download(&bad, &done).unwrap_err().contains("mismatch"));
    }
}
