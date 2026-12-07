use std::collections::HashMap;

use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const REPO_URL: &str = "https://github.com/girlglock/input-overlay";

#[derive(Debug, Serialize, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub release_url: String,
    pub body: String,

    //if release isnt valid (pre 1.9.0 will do that because i was very stupid) the button turns into open release page :aga:
    pub download: Option<Download>,
}

#[derive(Debug, Serialize, Clone)]
pub struct Download {
    pub url: String,
    pub sha256: String,
    pub exe: Option<String>,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,

    #[serde(default)]
    platforms: HashMap<String, ManifestFile>,
}

#[derive(Deserialize)]
struct ManifestFile {
    file: String,
    sha256: String,
    exe: Option<String>,
}

pub fn parse_ver(version: &str) -> (u32, u32, u32) {
    let trimmed = version.trim_start_matches('v');
    let mut parts = trimmed.splitn(3, '.');
    let number = |part: Option<&str>| part.and_then(|text| text.parse().ok()).unwrap_or(0u32);

    (
        number(parts.next()),
        number(parts.next()),
        number(parts.next()),
    )
}

pub async fn check(current_version: &str, dismissed: &[String], self_update: bool) -> Option<UpdateInfo> {
    let client = reqwest::Client::builder()
        .user_agent("input-overlay-ws")
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;

    let mut manifest: Manifest = client
        .get(format!("{REPO_URL}/releases/latest/download/update.json"))
        .send()
        .await
        .inspect_err(|e| tracing::warn!("update check: request failed.. {e}"))
        .ok()?
        .error_for_status()
        .inspect_err(|e| tracing::warn!("update check: bad status.. {e}"))
        .ok()?
        .json()
        .await
        .inspect_err(|e| tracing::warn!("update check: bad manifest.. {e}"))
        .ok()?;

    let version = manifest.version.trim_start_matches('v').to_string();

    if parse_ver(&version) <= parse_ver(current_version) {
        return None;
    }

    if dismissed
        .iter()
        .any(|dismissed_version| dismissed_version == &version)
    {
        return None;
    }

    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let file = manifest.platforms.remove(&platform);

    if self_update && file.is_none() {
        tracing::warn!("update check: no '{platform}' file in the manifest, linking the release page instead");
    }

    let download = file.filter(|_| self_update).map(|file| Download {
        url: format!("{REPO_URL}/releases/download/v{version}/{}", file.file),
        sha256: file.sha256,
        exe: file.exe,
    });

    Some(UpdateInfo {
        release_url: format!("{REPO_URL}/releases/tag/v{version}"),
        body: patchnotes(&client, &version).await.unwrap_or_default(),
        version,
        download,
    })
}

async fn patchnotes(client: &reqwest::Client, version: &str) -> Option<String> {
    client
        .get(format!("{REPO_URL}/releases/download/v{version}/patchnotes.md"))
        .send()
        .await
        .ok()?
        .error_for_status()
        .inspect_err(|e| tracing::warn!("update check: no patchnotes.. {e}"))
        .ok()?
        .text()
        .await
        .ok()
}

//check hash
pub async fn download_verified<F: Fn(u32, &str)>(download: &Download, emit: F) -> Result<Vec<u8>, String> {
    let bytes = download_bytes(&download.url, &emit).await?;

    emit(70, "verifying...");

    let hash = format!("{:x}", Sha256::digest(&bytes));

    if !hash.eq_ignore_ascii_case(download.sha256.trim()) {
        return Err("the download doesn't match the release's checksum, try again later".into());
    }

    Ok(bytes)
}

async fn download_bytes<F: Fn(u32, &str)>(url: &str, emit: F) -> Result<Vec<u8>, String> {
    emit(5, "connecting...");

    let client = reqwest::Client::builder()
        .user_agent("input-overlay-ws")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;

    let total = resp.content_length().unwrap_or(0);
    let mut downloaded = 0u64;
    let mut bytes = Vec::with_capacity(total as usize);

    let mut stream = resp.bytes_stream();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;

        downloaded += chunk.len() as u64;
        bytes.extend_from_slice(&chunk);

        if let Some(div) = (downloaded * 65).checked_div(total) {
            emit(
                5 + div as u32,
                &format!(
                    "downloading... {}kb / {}kb",
                    downloaded / 1024,
                    total / 1024
                ),
            );
        }
    }

    Ok(bytes)
}
