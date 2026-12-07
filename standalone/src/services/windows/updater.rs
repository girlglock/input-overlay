#![cfg(windows)]

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;

use crate::services::updater::{download_verified, Download, UpdateInfo};

//for a manifest without an exe name
const EXE_NAME: &str = "input-overlay-ws.exe";

pub async fn check(current_version: &str, dismissed: &[String]) -> Option<UpdateInfo> {
    crate::services::updater::check(current_version, dismissed, true).await
}

pub async fn download_and_apply(
    download: &Download,
    version: &str,
    current_exe: &Path,
    emit: &(dyn Fn(u32, &str) + Send + Sync),
) -> Result<(), String> {
    let zip_bytes = download_verified(download, &emit).await?;

    emit(72, "extracting...");

    let new_exe = extract_exe_from_zip(&zip_bytes, download.exe.as_deref().unwrap_or(EXE_NAME))?;

    emit(90, "scheduling restart...");
    schedule_replace(current_exe, &new_exe, version)?;

    emit(100, "restarting...");

    Ok(())
}

fn extract_exe_from_zip(zip_bytes: &[u8], exe_name: &str) -> Result<std::path::PathBuf, String> {
    let cursor = std::io::Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor).map_err(|e| e.to_string())?;

    let tmp_dir = std::env::temp_dir().join(format!("iov_update_{}", std::process::id()));

    std::fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;

    let out_path = tmp_dir.join(exe_name);

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;

        if Path::new(entry.name())
            .file_name()
            .and_then(|name| name.to_str())
            == Some(exe_name)
        {
            let mut buf = Vec::new();

            entry.read_to_end(&mut buf).map_err(|e| e.to_string())?;
            std::fs::write(&out_path, buf).map_err(|e| e.to_string())?;
            return Ok(out_path);
        }
    }

    Err(format!("'{exe_name}' not found in zip"))
}

fn schedule_replace(current_exe: &Path, new_exe: &Path, version: &str) -> Result<(), String> {
    let ps_path = |path: &Path| path.to_string_lossy().replace('\\', "/");

    let old_exe = current_exe.with_extension("old");
    let tmp_ps1 = std::env::temp_dir().join(format!("iov_upd_{}.ps1", std::process::id()));

    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         trap {{ \
           Add-Type -AssemblyName System.Windows.Forms; \
           [System.Windows.Forms.MessageBox]::Show(\"Update failed:`n$_\",\"Update Error\",0,16); \
           exit 1 \
         }}\n\
         Start-Sleep -Milliseconds 1200\n\
         $cur = \"{cur}\"\n\
         $new = \"{new}\"\n\
         $old = \"{old}\"\n\
         if (Test-Path $old) {{ Remove-Item $old -Force }}\n\
         Rename-Item -Path $cur -NewName $old -Force\n\
         Copy-Item -Path $new -Destination $cur -Force\n\
         Remove-Item $old -Force -ErrorAction SilentlyContinue\n\
         Remove-Item $new -Force -ErrorAction SilentlyContinue\n\
         Start-Process -FilePath $cur -ArgumentList \"--post-update\",\"{ver}\"\n",
        cur = ps_path(current_exe),
        new = ps_path(new_exe),
        old = ps_path(&old_exe),
        ver = version,
    );

    std::fs::write(&tmp_ps1, &script).map_err(|e| e.to_string())?;

    std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            tmp_ps1.to_str().unwrap_or(""),
        ])
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| e.to_string())?;

    Ok(())
}
