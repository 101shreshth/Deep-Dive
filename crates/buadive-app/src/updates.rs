//! Stable public GitHub releases only.
//!
//! Security model:
//! - Every auto-update downloads over HTTPS from GitHub Releases and verifies both exact asset
//!   byte size and GitHub's immutable SHA-256 asset digest (re-verified right before install).
//! - When an off-GitHub Ed25519 release public key is pinned at build time
//!   (`BUADIVE_RELEASE_PUBKEY` or `PINNED_RELEASE_PUBKEY_HEX`), auto-updates **strictly require**
//!   a detached `.sig` asset signed over the canonical `(tag, asset, size, sha256)` manifest and
//!   fail closed if missing or invalid.

use crate::package::{self, ASSET};
use anyhow::{anyhow, ensure, Context, Result};
use base64::Engine;
use ring::rand::SystemRandom;
use ring::signature::{Ed25519KeyPair, KeyPair, UnparsedPublicKey, ED25519};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::io::AsyncWriteExt;

/// The original installer must not replace Deep Dive, which is only published for Windows.
const SOURCE: &str = if cfg!(windows) { "101shreshth/Deep-Dive" } else { "AliSharjeell/BUADive" };
static AVAILABLE: parking_lot::Mutex<Option<String>> = parking_lot::Mutex::new(None);
const LIMIT: u64 = 128 * 1024 * 1024;
const SIG_LIMIT: u64 = 4096;
#[cfg(windows)]
const SIG_ASSET: &str = "Deep-Dive-Setup.exe.sig";
#[cfg(target_os = "macos")]
const SIG_ASSET: &str = "BUA-Dive-macOS-arm64.zip.sig";

/// Compile-time pinned Ed25519 public key (64 hex chars = 32 raw bytes) whose private key
/// is kept strictly **off GitHub** (generated via `buadive release-keygen`).
/// Can also be injected at release build time via `BUADIVE_RELEASE_PUBKEY=<64-hex>`.
const PINNED_RELEASE_PUBKEY_HEX: &str = "";

pub fn pinned_release_pubkey() -> Result<Option<[u8; 32]>> {
    let raw = option_env!("BUADIVE_RELEASE_PUBKEY")
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(PINNED_RELEASE_PUBKEY_HEX)
        .trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let bytes = decode_hex(raw).context("Invalid pinned Ed25519 release public key hex")?;
    let key: [u8; 32] = bytes
        .try_into()
        .map_err(|_| anyhow!("Pinned Ed25519 public key must be 32 bytes (64 hex chars)"))?;
    Ok(Some(key))
}

/// Canonical domain-separated signing payload preventing rollback, relabeling, and substitution.
pub fn canonical_release_payload(tag: &str, asset: &str, size: u64, sha256_hex: &str) -> Vec<u8> {
    format!(
        "buadive-release-v1\ntag={}\nasset={}\nsize={}\nsha256={}\n",
        tag.trim(),
        asset.trim(),
        size,
        sha256_hex.trim().to_ascii_lowercase()
    )
    .into_bytes()
}

/// Parses a detached `.sig` file (accepts either 128 hex chars or base64 for the 64-byte Ed25519
/// signature, ignoring blank lines and `#` comment lines).
pub fn parse_signature_bytes(raw: &str) -> Result<[u8; 64]> {
    let token = raw
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with('#'))
        .context("Release signature file is empty")?;
    let bytes = if token.len() == 128 && token.bytes().all(|b| b.is_ascii_hexdigit()) {
        decode_hex(token)?
    } else {
        base64::engine::general_purpose::STANDARD
            .decode(token)
            .context("Release signature is neither valid hex nor base64")?
    };
    bytes
        .try_into()
        .map_err(|_| anyhow!("Ed25519 signature must be exactly 64 bytes"))
}

/// Verifies an Ed25519 release signature against the canonical payload.
pub fn verify_release_signature(
    pubkey: &[u8; 32],
    tag: &str,
    asset: &str,
    size: u64,
    sha256_hex: &str,
    signature: &[u8; 64],
) -> Result<()> {
    let payload = canonical_release_payload(tag, asset, size, sha256_hex);
    let verifier = UnparsedPublicKey::new(&ED25519, pubkey);
    verifier
        .verify(&payload, signature)
        .map_err(|_| anyhow!("Release Ed25519 signature verification failed"))
}

/// Generates a new off-GitHub Ed25519 signing keypair and writes the PKCS#8 private key to `out`.
/// Returns the 64-char hex public key to embed in `PINNED_RELEASE_PUBKEY_HEX` or `BUADIVE_RELEASE_PUBKEY`.
pub fn generate_signing_keypair(out: &Path) -> Result<String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| anyhow!("Failed to generate Ed25519 signing keypair"))?;
    let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| anyhow!("Generated Ed25519 PKCS#8 keypair failed validation"))?;
    let pub_hex = encode_hex(kp.public_key().as_ref());
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let encoded_priv = format!(
        "# BUA Dive offline Ed25519 release signing private key (KEEP OFF GITHUB!)\n# pubkey={pub_hex}\n{}\n",
        base64::engine::general_purpose::STANDARD.encode(pkcs8.as_ref())
    );
    std::fs::write(out, encoded_priv)
        .with_context(|| format!("Failed to write private key to {}", out.display()))?;
    Ok(pub_hex)
}

/// Signs a built installer offline using a PKCS#8 private key file created by `generate_signing_keypair`,
/// writing `<installer>.sig` right beside it (or to `sig_out`).
pub fn sign_release_file(
    key_path: &Path,
    tag: &str,
    installer_path: &Path,
    sig_out: Option<&Path>,
) -> Result<(PathBuf, String)> {
    let raw_key = std::fs::read_to_string(key_path)
        .with_context(|| format!("Could not read signing key {}", key_path.display()))?;
    let b64 = raw_key
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .context("Signing key file is empty")?;
    let pkcs8 = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .context("Signing key file is not valid base64 PKCS#8")?;
    let kp = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| anyhow!("Invalid Ed25519 PKCS#8 private key"))?;

    let meta = std::fs::metadata(installer_path)
        .with_context(|| format!("Could not stat installer {}", installer_path.display()))?;
    let size = meta.len();
    let asset = installer_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(ASSET);
    let mut file = std::fs::File::open(installer_path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    let sha256_hex = format!("{:x}", hasher.finalize());

    let payload = canonical_release_payload(tag, asset, size, &sha256_hex);
    let sig = kp.sign(&payload);
    let sig_hex = encode_hex(sig.as_ref());

    let dest = sig_out
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(format!("{}.sig", installer_path.display())));
    let content = format!(
        "# buadive-release-v1 tag={tag} asset={asset} size={size} sha256={sha256_hex}\n{sig_hex}\n"
    );
    std::fs::write(&dest, content)
        .with_context(|| format!("Could not write signature to {}", dest.display()))?;
    Ok((dest, sha256_hex))
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn decode_hex(s: &str) -> Result<Vec<u8>> {
    ensure!(s.len() % 2 == 0, "Hex string must have even length");
    let mut out = Vec::with_capacity(s.len() / 2);
    for chunk in s.as_bytes().chunks_exact(2) {
        let hex = std::str::from_utf8(chunk)?;
        out.push(u8::from_str_radix(hex, 16)?);
    }
    Ok(out)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
}

struct Candidate {
    tag_name: String,
    version: Version,
    url: String,
    sig_url: Option<String>,
    size: u64,
    sig_size: u64,
    hash: String,
}

fn candidate(rel: Release, require_signature: bool) -> Result<Option<Candidate>> {
    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    let version = Version::parse(rel.tag_name.strip_prefix('v').unwrap_or(&rel.tag_name))?;
    if !version.pre.is_empty()
        || !version.build.is_empty()
        || version <= Version::parse(env!("CARGO_PKG_VERSION"))?
    {
        return Ok(None);
    }
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name == ASSET)
        .context("Release has no installer for this computer")?;
    ensure!(
        (1..=LIMIT).contains(&asset.size),
        "Unexpected installer size"
    );
    let (sig_url, sig_size) = if require_signature {
        let sig_asset = rel
            .assets
            .iter()
            .find(|a| a.name == SIG_ASSET)
            .with_context(|| format!("Release is missing detached Ed25519 signature ({SIG_ASSET})"))?;
        ensure!(
            (1..=SIG_LIMIT).contains(&sig_asset.size),
            "Unexpected signature size"
        );
        (
            Some(format!(
                "{}/{SOURCE}/releases/download/{}/{SIG_ASSET}",
                site("https://github.com"),
                rel.tag_name
            )),
            sig_asset.size,
        )
    } else {
        (None, 0)
    };
    let hash = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .context("No GitHub SHA-256 digest")?;
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid installer digest"
    );
    Ok(Some(Candidate {
        tag_name: rel.tag_name.clone(),
        version,
        url: format!(
            "{}/{SOURCE}/releases/download/{}/{ASSET}",
            site("https://github.com"),
            rel.tag_name
        ),
        sig_url,
        size: asset.size,
        sig_size,
        hash: hash.to_ascii_lowercase(),
    }))
}

struct Pending {
    file: PathBuf,
    hash: String,
    version: Version,
}
static PENDING: parking_lot::Mutex<Option<Pending>> = parking_lot::Mutex::new(None);
static RESTART: AtomicBool = AtomicBool::new(false);

/// Best-effort startup cleanup of leftover update downloads and previous-version backups.
pub fn cleanup_stale() {
    if let Ok(dir) = package::updates_dir() {
        cleanup_stale_in(&dir, None);
    }
    #[cfg(windows)]
    if let Ok(target) = package::installed_path() {
        if let Some(folder) = target.parent() {
            cleanup_previous_exes(folder);
        }
        if std::env::current_exe().is_ok_and(|current| same_exe_path(&current, &target)) {
            if let Err(e) = package::refresh_shortcut(&target) {
                tracing::warn!("The Start menu shortcut was not refreshed: {e:#}");
            }
        }
    }
}

fn cleanup_stale_in(updates_dir: &Path, keep_file: Option<&Path>) {
    let Ok(entries) = std::fs::read_dir(updates_dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if keep_file.is_some_and(|k| k == path) {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) == Some("download") {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
fn cleanup_previous_exes(install_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(install_dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let lower = name.to_ascii_lowercase();
        let stale_backup = lower.ends_with(".exe") && ["buadive.previous.", "buadive.failed.",
            "deep dive.previous.", "deep dive.failed."].iter().any(|stem| lower.starts_with(stem));
        if stale_backup {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A newer Deep Dive found by the last check.
pub fn available() -> Option<String> {
    AVAILABLE.lock().clone()
}

pub fn release_page(version: &str) -> String {
    format!("https://github.com/{SOURCE}/releases/tag/v{version}")
}

#[tokio::test]
#[ignore = "Reads the latest public release from GitHub."]
async fn the_latest_public_release_can_be_read() {
    println!("{} {:?}", check().await.unwrap(), available());
}

/// Test builds can read releases from a local server instead.
fn site(real: &str) -> String {
    #[cfg(debug_assertions)]
    if let Ok(local) = std::env::var("DEEP_DIVE_TEST_RELEASES") {
        return local;
    }
    real.into()
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .https_only(site("").is_empty())
        .user_agent(if cfg!(windows) { "Deep-Dive" } else { concat!("BUA-Dive/", env!("CARGO_PKG_VERSION")) })
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()?)
}

async fn latest(client: &reqwest::Client) -> Result<Option<Release>> {
    let response = client
        .get(format!("{}/repos/{SOURCE}/releases/latest", site("https://api.github.com")))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .context("GitHub could not be reached")?;
    if response.status() == 404 {
        return Ok(None);
    }
    Ok(Some(response.error_for_status().context("GitHub could not be reached")?.json().await?))
}

static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Looks for a newer version. Windows leaves the download to `download`.
pub async fn check() -> Result<String> {
    let _guard = LOCK.lock().await;
    if let Some(p) = PENDING.lock().as_ref() {
        return Ok(format!("Version {} ready", p.version));
    }
    let client = client()?;
    let Some(release) = latest(&client).await? else {
        return Ok("No public release yet".into());
    };
    let next = candidate(release, pinned_release_pubkey()?.is_some())?;
    if cfg!(windows) {
        let version = next.map(|n| n.version.to_string());
        *AVAILABLE.lock() = version.clone();
        return Ok(version.map_or_else(|| "Up to date".into(), |v| format!("Version {v} is available")));
    }
    match next {
        Some(next) => stage(&client, next, |_| {}).await,
        None => Ok("Up to date".into()),
    }
}

/// Fetches and verifies the newest version. `finish` installs it as the app closes.
pub async fn download(progress: impl Fn(u8)) -> Result<String> {
    let _guard = LOCK.lock().await;
    if let Some(p) = PENDING.lock().as_ref() {
        return Ok(format!("Version {} ready", p.version));
    }
    let client = client()?;
    let release = latest(&client).await?.context("No public release yet")?;
    let next = candidate(release, pinned_release_pubkey()?.is_some())?.context("Up to date")?;
    stage(&client, next, progress).await
}

async fn stage(client: &reqwest::Client, next: Candidate, progress: impl Fn(u8)) -> Result<String> {
    let (pending, signed) = fetch(client, next, &package::updates_dir()?, progress).await?;
    let label = format!("Version {} ready{}", pending.version, if signed { " (verified signature)" } else { "" });
    *PENDING.lock() = Some(pending);
    Ok(label)
}

/// The verified download, and whether it carried a signature.
async fn fetch(client: &reqwest::Client, next: Candidate, dir: &Path, progress: impl Fn(u8)) -> Result<(Pending, bool)> {
    let pubkey = pinned_release_pubkey()?;
    // 1. When an off-GitHub signing key is pinned, verify the detached Ed25519 signature BEFORE downloading!
    let verified_sig = if let (Some(pubkey), Some(sig_url)) = (pubkey.as_ref(), next.sig_url.as_deref()) {
        let sig_bytes_raw = client
            .get(sig_url)
            .timeout(Duration::from_secs(15))
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        ensure!(
            sig_bytes_raw.len() as u64 == next.sig_size && sig_bytes_raw.len() as u64 <= SIG_LIMIT,
            "Unexpected signature file size"
        );
        let sig_text = std::str::from_utf8(&sig_bytes_raw).context("Signature file is not UTF-8")?;
        let signature = parse_signature_bytes(sig_text)?;
        verify_release_signature(pubkey, &next.tag_name, ASSET, next.size, &next.hash, &signature)?;
        Some(signature)
    } else {
        None
    };

    // 2. Download installer and verify exact byte size + SHA-256 (cleaning up partial file on error).
    tokio::fs::create_dir_all(dir).await?;
    let file = dir.join(format!("{}.download", std::process::id()));
    let download = async {
        let mut response = client.get(&next.url).send().await?.error_for_status()?;
        let mut out = tokio::fs::File::create(&file).await?;
        let mut sha = Sha256::new();
        let (mut size, mut shown) = (0, 0);
        while let Some(chunk) = response.chunk().await? {
            size += chunk.len() as u64;
            ensure!(size <= next.size, "Unexpected response size");
            sha.update(&chunk);
            out.write_all(&chunk).await?;
            let percent = (size * 100 / next.size) as u8;
            if percent != shown {
                shown = percent;
                progress(percent);
            }
        }
        out.flush().await?;
        drop(out);
        let computed_hash = format!("{:x}", sha.finalize());
        ensure!(
            size == next.size && computed_hash == next.hash,
            "The download was damaged. Nothing was changed"
        );
        if let (Some(pubkey), Some(signature)) = (pubkey.as_ref(), verified_sig.as_ref()) {
            verify_release_signature(pubkey, &next.tag_name, ASSET, size, &computed_hash, signature)?;
        }
        Ok::<(), anyhow::Error>(())
    }
    .await;
    if let Err(err) = download {
        let _ = tokio::fs::remove_file(&file).await;
        return Err(err);
    }

    Ok((Pending { file, hash: next.hash, version: next.version }, verified_sig.is_some()))
}

pub fn ready() -> bool {
    PENDING.lock().is_some()
}
pub fn restart() {
    RESTART.store(true, Ordering::Release);
}
pub fn finish() -> Result<()> {
    let Some(next) = PENDING.lock().take() else {
        return Ok(());
    };
    install(next, RESTART.load(Ordering::Acquire))
}

#[cfg(unix)]
fn install(next: Pending, restart: bool) -> Result<()> {
    let result = match package::installed_path() {
        Err(err) if restart => Err(err),
        Err(_) => Ok(()),
        Ok(target) => verify_file(&next.file, &next.hash)
            .and_then(|_| package::replace_bundle(&target, &next.file))
            .and_then(|_| if restart { package::launch(&target) } else { Ok(()) }),
    };
    let _ = std::fs::remove_file(next.file);
    result
}

#[cfg(windows)]
fn same_exe_path(a: &Path, b: &Path) -> bool {
    fn norm(p: &Path) -> String {
        let resolved = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let s = resolved.to_string_lossy();
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_ascii_lowercase()
    }
    norm(a) == norm(b)
}

#[cfg(windows)]
fn install(next: Pending, restart: bool) -> Result<()> {
    let target = package::installed_path()?;
    let current = std::env::current_exe()?;
    let installed = same_exe_path(&current, &target);
    tracing::info!(
        "updates::install: version={} installed={} restart={} current={} target={}",
        next.version,
        installed,
        restart,
        current.display(),
        target.display()
    );
    if !installed && !restart {
        let _ = std::fs::remove_file(next.file);
        return Ok(());
    }
    if !installed {
        verify_file(&next.file, &next.hash)?;
        package::setup(&next.file, true)?;
        let _ = std::fs::remove_file(next.file);
        return Ok(());
    }
    let result = replace_image(&target, &next.file, &next.hash, restart);
    if result.is_err() && restart {
        // The version that was running is back in place. Do not leave the user without it.
        let _ = package::launch_app(&target);
    }
    result
}

#[cfg(windows)]
fn replace_image(
    target: &Path,
    staged: &Path,
    hash: &str,
    restart: bool,
) -> Result<()> {
    verify_file(staged, hash)?;
    // Rename our own image on exit. Never overwrite another running application.
    let backup = target.with_extension(format!("previous.{}.exe", std::process::id()));
    let _ = std::fs::remove_file(&backup);
    package::rename_with_retry(target, &backup)?;
    if let Err(err) = package::rename_with_retry(staged, target) {
        let _ = package::rename_with_retry(&backup, target);
        return Err(err.into());
    }
    if restart {
        if let Err(err) = package::launch_app(target) {
            let failed = target.with_extension(format!("failed.{}.exe", std::process::id()));
            let _ = std::fs::remove_file(&failed);
            let _ = package::rename_with_retry(target, &failed);
            let _ = package::rename_with_retry(&backup, target);
            let _ = std::fs::remove_file(&failed);
            return Err(err);
        }
    }
    Ok(())
}

fn verify_file(file: &Path, expected: &str) -> Result<()> {
    let mut input = std::fs::File::open(file)?;
    let mut hash = Sha256::new();
    std::io::copy(&mut input, &mut hash)?;
    ensure!(
        format!("{:x}", hash.finalize()) == expected,
        "Update changed after download"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_upgrades_require_matching_asset_digest_and_signature_asset() -> Result<()> {
        let release = |tag: &str| Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![
                Asset {
                    name: ASSET.into(),
                    size: 5,
                    digest: Some(format!("sha256:{}", "a".repeat(64))),
                },
                Asset {
                    name: SIG_ASSET.into(),
                    size: 160,
                    digest: None,
                },
            ],
        };
        assert!(candidate(release("v0.0.1"), true)?.is_none());
        assert!(candidate(release("v99.0.0-beta.1"), true)?.is_none());
        assert!(candidate(release(env!("CARGO_PKG_VERSION")), true)?.is_none());
        let ok = candidate(release("v99.0.0"), true)?.unwrap();
        assert!(ok.url.ends_with(&format!("/v99.0.0/{ASSET}")));
        assert!(ok.sig_url.as_deref().unwrap().ends_with(&format!("/v99.0.0/{SIG_ASSET}")));

        let mut no_digest = release("v99.0.0");
        no_digest.assets[0].digest = None;
        assert!(candidate(no_digest, false).is_err());

        // Missing detached Ed25519 signature asset MUST be rejected when a signing key is pinned,
        // while digest-verified releases succeed when no key is pinned yet.
        let mut no_sig = release("v99.0.0");
        no_sig.assets.pop();
        assert!(candidate(no_sig, true).is_err());
        let mut no_sig_digest_only = release("v99.0.0");
        no_sig_digest_only.assets.pop();
        let digest_ok = candidate(no_sig_digest_only, false)?.unwrap();
        assert!(digest_ok.sig_url.is_none());

        assert!(candidate(release("../other"), false).is_err());
        Ok(())
    }

    #[test]
    fn ed25519_release_signing_rejects_tampered_binary_wrong_tag_and_forged_key() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("bua-ed25519-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let key_path = dir.join("release.key");
        let other_key_path = dir.join("attacker.key");
        let installer = dir.join(ASSET);
        std::fs::write(&installer, b"legitimate-installer-bytes")?;

        let pub_hex = generate_signing_keypair(&key_path)?;
        let other_pub_hex = generate_signing_keypair(&other_key_path)?;
        let pubkey: [u8; 32] = decode_hex(&pub_hex)?.try_into().unwrap();
        let other_pubkey: [u8; 32] = decode_hex(&other_pub_hex)?.try_into().unwrap();

        let (sig_path, sha_hex) = sign_release_file(&key_path, "v3.0.0", &installer, None)?;
        let sig = parse_signature_bytes(&std::fs::read_to_string(&sig_path)?)?;
        let size = std::fs::metadata(&installer)?.len();

        // 1. Valid signature passes
        verify_release_signature(&pubkey, "v3.0.0", ASSET, size, &sha_hex, &sig)?;
        // 2. Compromised GitHub account substituting malicious bytes + matching SHA-256 fails!
        let evil_hash = format!("{:x}", Sha256::digest(b"malware-bytes"));
        assert!(verify_release_signature(&pubkey, "v3.0.0", ASSET, 13, &evil_hash, &sig).is_err());
        // 3. Version rollback / tag relabeling fails!
        assert!(verify_release_signature(&pubkey, "v3.0.1", ASSET, size, &sha_hex, &sig).is_err());
        // 4. Signature verified against wrong public key fails!
        assert!(verify_release_signature(&other_pubkey, "v3.0.0", ASSET, size, &sha_hex, &sig).is_err());

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn update_rejects_tampering_and_restores_unlaunchable_replacements() -> Result<()> {
        let root = std::env::temp_dir().join(format!("bua-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root)?;
        let current = root.join("buadive.exe");
        let staged = root.join("release.download");
        let hash = format!("{:x}", Sha256::digest(b"next"));
        std::fs::write(&current, b"original")?;
        std::fs::write(&staged, b"corrupt")?;
        assert!(replace_image(&current, &staged, &hash, false).is_err());
        assert_eq!(std::fs::read(&current)?, b"original");
        std::fs::write(&staged, b"next")?;
        assert!(replace_image(&current, &staged, &hash, true).is_err());
        assert_eq!(std::fs::read(&current)?, b"original");
        std::fs::write(&staged, b"next")?;
        replace_image(&current, &staged, &hash, false)?;
        assert_eq!(std::fs::read(&current)?, b"next");
        cleanup_previous_exes(&root);
        assert!(current.exists());
        assert_eq!(std::fs::read_dir(&root)?.count(), 1);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn same_exe_path_ignores_windows_case_and_verbatim_prefix() {
        let a = Path::new(r"C:\Users\Alice\AppData\Local\Programs\BUA Dive\buadive.exe");
        let b = Path::new(r"\\?\c:\users\alice\appdata\local\programs\bua dive\BUADIVE.EXE");
        assert!(same_exe_path(a, b));
        assert!(!same_exe_path(a, Path::new(r"C:\Temp\buadive.exe")));
    }

    #[tokio::test]
    async fn a_download_is_kept_only_if_it_is_complete_and_unchanged() -> Result<()> {
        use tokio::io::AsyncReadExt;
        let dir = std::env::temp_dir().join(format!("deep-dive-fetch-{}", std::process::id()));
        let body = vec![7u8; 300_000];
        let hash = format!("{:x}", Sha256::digest(&body));
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("http://{}/setup", server.local_addr()?);
        let served = body.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = server.accept().await {
                let _ = stream.read(&mut [0; 2048]).await;
                let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", served.len());
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&served).await;
            }
        });
        let next = |size: usize, hash: &str| Candidate {
            tag_name: "v99.0.0".into(), version: Version::new(99, 0, 0), url: url.clone(), sig_url: None,
            size: size as u64, sig_size: 0, hash: hash.into(),
        };
        let client = reqwest::Client::new();
        let seen = parking_lot::Mutex::new(Vec::new());
        let (pending, signed) = fetch(&client, next(body.len(), &hash), &dir, |p| seen.lock().push(p)).await?;
        assert!(!signed && std::fs::read(&pending.file)? == body);
        let seen = seen.into_inner();
        assert!(seen.last() == Some(&100) && seen.is_sorted_by(|a, b| a < b), "{seen:?}");
        std::fs::remove_file(pending.file)?;
        for (size, hash) in [(body.len(), "0".repeat(64)), (body.len() + 1, hash.clone()), (body.len() - 1, hash)] {
            assert!(fetch(&client, next(size, &hash), &dir, |_| {}).await.is_err());
            assert_eq!(std::fs::read_dir(&dir)?.count(), 0);
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn cleanup_stale_removes_leftover_downloads_only() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("bua-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        let old = dir.join("1234.download");
        let active = dir.join("5678.download");
        let keep = dir.join("notes.txt");
        std::fs::write(&old, b"old")?;
        std::fs::write(&active, b"active")?;
        std::fs::write(&keep, b"keep")?;
        cleanup_stale_in(&dir, Some(&active));
        assert!(!old.exists());
        assert!(active.exists());
        assert!(keep.exists());
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const SIG_ASSET: &str = "BUA-Dive-Linux-x86_64.sig";
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const SIG_ASSET: &str = "BUA-Dive-Linux-aarch64.sig";
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "x86_64"))
))]
const SIG_ASSET: &str = "BUA-Dive-Linux-source-only.sig";
