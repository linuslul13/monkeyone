//! Updates from GitHub's latest release: look, download, verify, install.
//! The installation itself runs through the system's package manager, which
//! asks for the administrator password (polkit).

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::trf;
use crate::lang::tr;
use crate::model::{Update, APP_ID, APP_VERSION};

const LATEST: &str = "https://api.github.com/repos/linuslul13/monkeyone/releases/latest";
/// Everything we download has to come from here.
const DOWNLOADS: &str = "https://github.com/linuslul13/monkeyone/releases/";
const CHECKSUMS: &str = "SHA256SUMS";
const MAX_PACKAGE: u64 = 300 * 1024 * 1024;

/// How this copy of the app got onto the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Package {
    Deb,
    Rpm,
    /// Built from source, or a system whose packages we cannot install.
    Other,
}

impl Package {
    pub fn detect() -> Self {
        let succeeds = |program: &str, args: &[&str]| {
            Process::new(program).args(args).output().is_ok_and(|o| o.status.success())
        };
        // Image-based systems (Silverblue …) have no writable /usr.
        if Path::new("/run/ostree-booted").exists() || !Path::new("/usr/bin/pkexec").exists() {
            return Package::Other;
        }
        let ours = std::env::current_exe().is_ok_and(|p| p.starts_with("/usr/bin"));
        if ours && Path::new("/usr/bin/apt-get").exists() && succeeds("dpkg-query", &["-W", APP_ID]) {
            Package::Deb
        } else if ours && Path::new("/usr/bin/dnf").exists() && succeeds("rpm", &["-q", APP_ID]) {
            Package::Rpm
        } else {
            Package::Other
        }
    }

    fn matches(self, file: &str) -> bool {
        let arch = std::env::consts::ARCH;
        match self {
            Package::Deb => file.ends_with(&format!("_{}.deb", if arch == "aarch64" { "arm64" } else { "amd64" })),
            Package::Rpm => file.ends_with(&format!(".{arch}.rpm")),
            Package::Other => false,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Where releases live. Tests point this at a local server.
pub struct Source {
    latest: String,
    downloads: String,
    cache: PathBuf,
}

impl Default for Source {
    fn default() -> Self {
        // Try the whole way from a local server (debug builds only).
        #[cfg(debug_assertions)]
        if let Ok(base) = std::env::var("MONKEY_UPDATE_URL") {
            let cache = std::env::temp_dir().join(APP_ID).join("updates");
            return Source { latest: format!("{base}/latest"), downloads: format!("{base}/releases/"), cache };
        }
        Source {
            latest: LATEST.into(),
            downloads: DOWNLOADS.into(),
            cache: dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join(APP_ID).join("updates"),
        }
    }
}

impl Source {
    /// Looks for a newer release and downloads the package for this system.
    /// `progress` gets every state in between, the final one is returned.
    /// Blocks: call it off the async threads.
    pub fn fetch(&self, package: Package, progress: impl Fn(Update)) -> Result<Update> {
        let agent = self.agent();
        let mut response = agent
            .get(&self.latest)
            .header("Accept", "application/vnd.github+json")
            .call()
            .context(tr("GitHub ist nicht erreichbar", "GitHub is not reachable"))?;
        if response.status() == 404 {
            // Also the answer for a repository that is not public.
            bail!("{}", tr("Auf GitHub ist kein öffentliches Release zu finden", "There is no public release on GitHub"));
        }
        if !response.status().is_success() {
            bail!("{}", trf!("GitHub antwortet mit {}", "GitHub answers with {}"; response.status()));
        }
        let release: Release = serde_json::from_str(&response.body_mut().read_to_string()?)?;
        let version = release.tag_name.trim_start_matches('v').to_string();
        if !newer(&version, APP_VERSION) {
            let _ = std::fs::remove_dir_all(&self.cache);
            return Ok(Update::Current);
        }

        let page = release.html_url;
        self.check_url(&page)?;
        let Some(asset) = release.assets.iter().find(|a| package.matches(&a.name)) else {
            return Ok(Update::Manual { version, page });
        };
        let sums = release
            .assets
            .iter()
            .find(|a| a.name == CHECKSUMS)
            .ok_or_else(|| anyhow!("{}", trf!("Prüfsummen fehlen im Release {version}", "Checksums are missing in release {version}")))?;
        self.check_url(&sums.browser_download_url)?;
        let sums = agent.get(&sums.browser_download_url).call()?.body_mut().read_to_string()?;
        let sha256 = checksum_for(&sums, &asset.name)
            .ok_or_else(|| anyhow!("{}", trf!("Keine Prüfsumme für {}", "No checksum for {}"; asset.name)))?;

        let file = self.cache.join(safe_name(&asset.name)?);
        if verify(&file, &sha256).is_err() {
            progress(Update::Downloading { version: version.clone(), percent: 0 });
            self.download(&agent, asset, &file, |percent| {
                progress(Update::Downloading { version: version.clone(), percent })
            })?;
            if let Err(e) = verify(&file, &sha256) {
                let _ = std::fs::remove_file(&file);
                return Err(e);
            }
        }
        Ok(Update::Ready { version, page, file, sha256 })
    }

    fn agent(&self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .https_only(self.latest.starts_with("https://"))
            .user_agent(format!("{APP_ID}/{APP_VERSION}"))
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_recv_body(Some(Duration::from_secs(30 * 60)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    // The certificates of the system, also behind a company proxy.
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .new_agent()
    }

    fn check_url(&self, url: &str) -> Result<()> {
        if !url.starts_with(&self.downloads) {
            bail!("{}", trf!("Unerwartete Adresse im Release: {url}", "Unexpected address in the release: {url}"));
        }
        Ok(())
    }

    fn download(&self, agent: &ureq::Agent, asset: &Asset, to: &Path, progress: impl Fn(u8)) -> Result<()> {
        self.check_url(&asset.browser_download_url)?;
        // Packages of earlier updates are not needed any more.
        let _ = std::fs::remove_dir_all(&self.cache);
        std::fs::create_dir_all(&self.cache)?;

        let response = agent.get(&asset.browser_download_url).call()?;
        if !response.status().is_success() {
            bail!("{}", trf!("Download fehlgeschlagen: {}", "Download failed: {}"; response.status()));
        }
        let total = response.body().content_length().unwrap_or(0);
        let part = to.with_extension("part");
        let mut out = File::create(&part)?;
        let mut body = response.into_body().into_with_config().limit(MAX_PACKAGE).reader();
        let (mut buf, mut done, mut shown) = (vec![0u8; 64 * 1024], 0u64, 0u8);
        loop {
            let n = body.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            done += n as u64;
            let percent = (done * 100).checked_div(total).unwrap_or(0).min(100) as u8;
            if percent > shown {
                shown = percent;
                progress(percent);
            }
        }
        out.sync_all()?;
        std::fs::rename(&part, to)?;
        Ok(())
    }
}

/// Installs a downloaded package. Returns `false` if the password prompt was
/// cancelled. Blocks until the package manager is done.
pub fn install(package: Package, file: &Path, sha256: &str) -> Result<bool> {
    // The file sat in the user's cache for a while.
    verify(file, sha256)?;
    let mut cmd = Process::new("/usr/bin/pkexec");
    match package {
        Package::Deb => cmd.args(["/usr/bin/apt-get", "install", "-y", "-o", "Dpkg::Options::=--force-confold"]),
        Package::Rpm => cmd.args(["/usr/bin/dnf", "install", "-y"]),
        Package::Other => bail!("{}", trf!("Dieses System installiert Updates nicht über Pakete", "This system does not install updates as packages")),
    };
    let out = cmd.arg(file).stdin(std::process::Stdio::null()).output().context(tr("pkexec fehlt", "pkexec is missing"))?;
    match out.status.code() {
        Some(0) => {
            let _ = std::fs::remove_file(file);
            Ok(true)
        }
        Some(126) => Ok(false), // dialog dismissed
        Some(127) => bail!("{}", trf!("Die Installation wurde nicht erlaubt", "The installation was not allowed")),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr);
            let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or(tr("unbekannter Fehler", "unknown error"));
            bail!("{}", last.trim())
        }
    }
}

/// Replaces the running app with the version that was just installed.
pub fn restart() -> std::io::Error {
    use std::os::unix::process::CommandExt;
    Process::new(format!("/usr/bin/{APP_ID}")).arg("--no-autoconnect").exec()
}

/// `1.10.0` is newer than `1.9.3`. Anything that is not a plain version is not.
fn newer(candidate: &str, current: &str) -> bool {
    let parse = |v: &str| -> Option<Vec<u64>> { v.split('.').map(|n| n.parse().ok()).collect() };
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
}

fn checksum_for(sums: &str, file: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        (name.trim_start().trim_start_matches('*') == file && sum.len() == 64).then(|| sum.to_lowercase())
    })
}

/// The name comes from the network and becomes a path and an argument.
fn safe_name(name: &str) -> Result<&str> {
    let ok = name.starts_with(APP_ID) && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-+~".contains(c));
    if !ok {
        bail!("{}", trf!("Unerwarteter Dateiname im Release: {name}", "Unexpected file name in the release: {name}"));
    }
    Ok(name)
}

fn verify(file: &Path, sha256: &str) -> Result<()> {
    let mut hasher = Sha256::new();
    let mut f = File::open(file)?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let actual: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if actual != sha256 {
        bail!("{}", trf!("Die Prüfsumme des Updates stimmt nicht", "The checksum of the update does not match"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Mutex;

    const PACKAGE: &[u8] = b"not really a package";

    fn sha(data: &[u8]) -> String {
        Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A tiny GitHub: `/latest`, the checksums and the packages.
    fn github(tag: &'static str, sums: String) -> Source {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let assets = base.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request = String::new();
                reader.read_line(&mut request).unwrap();
                let mut header = String::new();
                while reader.read_line(&mut header).unwrap() > 2 {
                    header.clear();
                }
                let path = request.split(' ').nth(1).unwrap_or_default();
                let asset = |n: &str| format!(r#"{{"name":"{n}","browser_download_url":"{assets}/releases/{n}"}}"#);
                let (status, body) = match path {
                    "/latest" if tag.is_empty() => ("404 Not Found", b"{}".to_vec()),
                    "/latest" => (
                        "200 OK",
                        format!(
                            r#"{{"tag_name":"{tag}","html_url":"{assets}/releases/tag/{tag}","assets":[{},{},{},{}]}}"#,
                            asset("SHA256SUMS"),
                            asset("monkeyone_9.0.0-1_amd64.deb"),
                            asset("monkeyone-9.0.0-1.fc45.src.rpm"),
                            asset("monkeyone-9.0.0-1.fc45.x86_64.rpm"),
                        )
                        .into_bytes(),
                    ),
                    "/releases/SHA256SUMS" => ("200 OK", sums.clone().into_bytes()),
                    _ => ("200 OK", PACKAGE.to_vec()),
                };
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                stream.write_all(&body).unwrap();
            }
        });
        let cache = std::env::temp_dir().join(format!("monkeyone-test-{}-{}", std::process::id(), base.rsplit(':').next().unwrap()));
        Source { latest: format!("{base}/latest"), downloads: format!("{base}/releases/"), cache }
    }

    fn good_sums() -> String {
        let s = sha(PACKAGE);
        format!("{s}  monkeyone_9.0.0-1_amd64.deb\n{s} *monkeyone-9.0.0-1.fc45.x86_64.rpm\n")
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn downloads_the_package_for_this_system() {
        for (package, name) in [(Package::Deb, "monkeyone_9.0.0-1_amd64.deb"), (Package::Rpm, "monkeyone-9.0.0-1.fc45.x86_64.rpm")] {
            let source = github("v9.0.0", good_sums());
            let steps = Mutex::new(vec![]);
            let Update::Ready { version, file, .. } = source.fetch(package, |u| steps.lock().unwrap().push(u)).unwrap() else {
                panic!("no update")
            };
            assert_eq!((version.as_str(), file.file_name().unwrap().to_str().unwrap()), ("9.0.0", name));
            assert_eq!(std::fs::read(&file).unwrap(), PACKAGE);
            assert!(matches!(steps.lock().unwrap().last(), Some(Update::Downloading { percent: 100, .. })));
            // The second look uses the file that is already there.
            source.fetch(package, |u| panic!("downloaded again: {u:?}")).unwrap();
            std::fs::remove_dir_all(&source.cache).unwrap();
        }
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn refuses_a_package_with_the_wrong_checksum() {
        let source = github("v9.0.0", good_sums().replace(&sha(PACKAGE), &"0".repeat(64)));
        assert!(source.fetch(Package::Deb, |_| {}).is_err());
        assert!(!source.cache.join("monkeyone_9.0.0-1_amd64.deb").exists());
        let _ = std::fs::remove_dir_all(&source.cache);
        assert!(github("v9.0.0", String::new()).fetch(Package::Deb, |_| {}).is_err());
    }

    #[test]
    fn stays_quiet_without_a_newer_release() {
        // No release, or a private repository: nobody knows whether this version is current.
        assert!(github("", String::new()).fetch(Package::Deb, |_| {}).is_err());
        assert_eq!(github("v0.0.1", String::new()).fetch(Package::Deb, |_| {}).unwrap(), Update::Current);
        assert!(matches!(github("v9.0.0", good_sums()).fetch(Package::Other, |_| {}).unwrap(), Update::Manual { .. }));
    }

    #[test]
    fn rejects_foreign_addresses_and_names() {
        let mut source = github("v9.0.0", good_sums());
        source.downloads = DOWNLOADS.into();
        assert!(source.fetch(Package::Deb, |_| {}).is_err());
        for name in ["../monkeyone.deb", "monkeyone/../x.deb", "-o.deb", "monkeyone;x.deb"] {
            assert!(safe_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn compares_versions_by_number() {
        assert!(newer("1.10.0", "1.9.3") && newer("2.0", "1.9.9"));
        assert!(!newer("1.0.0", "1.0.0") && !newer("1.0.0", "1.0.1") && !newer("2.0.0-beta", "1.0.0") && !newer("", "1.0.0"));
    }
}
