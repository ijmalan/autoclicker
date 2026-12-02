use serde_json::Value;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn silent_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

pub const GITHUB_REPO: &str = "ijmalan/autoclicker";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub download_url: String,
    pub is_newer: bool,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let trimmed = s.trim().trim_start_matches('v').trim_start_matches('V');
    let core = trimmed.split('-').next().unwrap_or(trimmed);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest_tag: &str, current: &str) -> bool {
    match (parse_semver(latest_tag), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn check_latest_release(repo: &str) -> Result<ReleaseInfo, String> {
    let repo = repo.trim().trim_matches('/');
    if !repo.contains('/') || repo.split('/').count() != 2 {
        return Err("Format repo harus 'username/nama-repo' (contoh: sakata/mnxmn-autoclicker)".into());
    }

    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let output = silent_command("curl.exe")
        .args([
            "-sS",
            "-L",
            "--max-time",
            "12",
            "-H",
            "User-Agent: MNXMN-AutoClicker",
            "-H",
            "Accept: application/vnd.github+json",
            &url,
        ])
        .output()
        .map_err(|e| format!("Gagal menjalankan curl.exe: {e}"))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Gagal terhubung ke GitHub: {}", err.trim()));
    }

    let json: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Respon GitHub tidak valid: {e}"))?;

    if let Some(msg) = json.get("message").and_then(|v| v.as_str()) {
        return Err(format!("GitHub: {msg}"));
    }

    let tag_name = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Tag rilis tidak ditemukan di GitHub.".to_string())?
        .to_string();

    let assets = json
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Belum ada file .exe pada rilis ini.".to_string())?;

    let download_url = assets
        .iter()
        .filter_map(|a| {
            let name = a.get("name")?.as_str()?;
            let dl = a.get("browser_download_url")?.as_str()?;
            if name.to_lowercase().ends_with(".exe") {
                Some(dl.to_string())
            } else {
                None
            }
        })
        .next()
        .ok_or_else(|| "File .exe belum tersedia di GitHub Release.".to_string())?;

    let is_newer = is_newer_version(&tag_name, current_version());

    Ok(ReleaseInfo {
        tag_name,
        download_url,
        is_newer,
    })
}

pub fn download_and_apply_update(download_url: &str) -> Result<(), String> {
    let cur_exe =
        std::env::current_exe().map_err(|e| format!("Gagal membaca lokasi exe: {e}"))?;
    let new_exe = cur_exe.with_extension("exe.new");

    let new_str = new_exe
        .to_str()
        .ok_or_else(|| "Path file sementara tidak valid.".to_string())?
        .strip_prefix(r"\\?\")
        .unwrap_or_else(|| new_exe.to_str().unwrap_or(""));
    let cur_str = cur_exe
        .to_str()
        .ok_or_else(|| "Path file aplikasi tidak valid.".to_string())?
        .strip_prefix(r"\\?\")
        .unwrap_or_else(|| cur_exe.to_str().unwrap_or(""));

    let status = silent_command("curl.exe")
        .args(["-sS", "-L", "--max-time", "60", "-o", new_str, download_url])
        .status()
        .map_err(|e| format!("Gagal download update: {e}"))?;

    if !status.success() {
        let _ = std::fs::remove_file(&new_exe);
        return Err("Download file update gagal.".into());
    }

    let meta = std::fs::metadata(&new_exe)
        .map_err(|e| format!("File update tidak ditemukan: {e}"))?;
    if meta.len() < 100_000 {
        let _ = std::fs::remove_file(&new_exe);
        return Err("File update terlalu kecil / corrupt.".into());
    }

    // Write a clean temporary .bat script to avoid cmd.exe nested-quote escaping bugs
    let bat_path = std::env::temp_dir().join("mnxmn_self_update.bat");
    let bat_content = format!(
        "@echo off\r\ntimeout /t 2 /nobreak >nul\r\nmove /Y \"{new_str}\" \"{cur_str}\" >nul\r\nstart \"\" \"{cur_str}\"\r\ndel \"%~f0\"\r\n"
    );
    std::fs::write(&bat_path, bat_content)
        .map_err(|e| format!("Gagal membuat skrip update: {e}"))?;

    let bat_str = bat_path
        .to_str()
        .ok_or_else(|| "Path skrip update tidak valid.".to_string())?;

    silent_command("cmd.exe")
        .args(["/C", bat_str])
        .spawn()
        .map_err(|e| format!("Gagal menjalankan proses penggantian exe: {e}"))?;

    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_works() {
        assert!(is_newer_version("v1.0.1", "1.0.0"));
        assert!(is_newer_version("v1.1.0", "1.0.9"));
        assert!(is_newer_version("2.0.0", "1.9.9"));
        assert!(!is_newer_version("v1.0.0", "1.0.0"));
        assert!(!is_newer_version("v0.9.9", "1.0.0"));
    }
}
