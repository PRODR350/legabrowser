//! Relie un dossier existant ou monte un partage SMB, sans copier la bibliothèque sur le PC.

use crate::files;
use anyhow::{ensure, Result};
use std::path::{Component, PathBuf};
use std::process::{Command, Stdio};

/// Accepte directement un disque Windows déjà monté, par exemple X:\SamplePacks.
pub fn existing_path(path: &str) -> Result<PathBuf> {
    let path = PathBuf::from(path.trim().trim_matches('"'));
    ensure!(path.is_absolute() && !path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)),
        "Indique un chemin absolu vers le dossier Samples, par exemple X:\\SamplePacks");
    Ok(path)
}

pub fn existing(path: &str) -> Result<PathBuf> {
    let path = existing_path(path)?;
    ensure!(path.is_dir(), "Dossier inaccessible : vérifie que le disque réseau est connecté et que le chemin est exact");
    Ok(path)
}

pub fn validate(server: &str, share: &str, letter: &str) -> Result<(String, String, PathBuf)> {
    ensure!(files::origin(server).is_some(), "Adresse du serveur invalide");
    let parts: Vec<_> = share.strip_prefix(r"\\").unwrap_or("").split('\\').collect();
    let host = parts.first().copied().unwrap_or("");
    ensure!(parts.len() >= 2 && host.len() >= 2 && host != ".."
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')),
        "Utilise le nom DNS ou l'adresse IPv4 du partage SMB");
    ensure!(parts[1].len() >= 2 && parts[1] != ".."
        && parts[1].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')),
        "Nom du partage SMB invalide");
    let drive = letter.trim_end_matches(':').to_ascii_uppercase();
    ensure!(drive.len() == 1 && drive.as_bytes()[0].is_ascii_uppercase() && !matches!(drive.as_str(), "A" | "B" | "C"),
        "Choisis une lettre de disque entre D et Z");
    let drive = format!("{drive}:");
    let mut library = PathBuf::from(format!("{drive}\\"));
    for part in &parts[2..] {
        ensure!(files::component(part).is_ok_and(|clean| clean == *part), "Sous-dossier SMB invalide");
        library.push(part);
    }
    Ok((format!(r"\\{}\{}", host, parts[1]), drive, library))
}

#[cfg(windows)]
pub fn mount(server: &str, share: &str, letter: &str) -> Result<PathBuf> {
    use std::os::windows::process::CommandExt;
    let (remote, drive, library) = validate(server, share, letter)?;
    let root = PathBuf::from(format!("{drive}\\"));
    ensure!(!root.exists(), "Cette lettre de disque est déjà utilisée");
    // Aucun mot de passe n'est demandé ni stocké par l'application. Windows
    // utilise ses identifiants et refuse le montage si SMB 3 n'est pas chiffré.
    let script = format!(
        "New-SmbMapping -LocalPath '{drive}' -RemotePath '{remote}' -Persistent $true -RequirePrivacy $true -RequireIntegrity $true -ErrorAction Stop | Out-Null"
    );
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(Stdio::null())
        .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
        .output()?;
    ensure!(output.status.success(),
        "Montage impossible : partage inaccessible ou chiffrement SMB 3 indisponible (code {}). Vérifie le partage et les identifiants Windows.",
        output.status.code().unwrap_or(-1));
    ensure!(library.is_dir(), "Le disque a été monté mais le dossier des samples est inaccessible");
    Ok(library)
}

#[cfg(not(windows))]
pub fn mount(_: &str, _: &str, _: &str) -> Result<PathBuf> {
    anyhow::bail!("Le montage de disque est disponible sur Windows uniquement")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_mapped_drive_needs_no_new_smb_mapping() {
        assert_eq!(existing_path(r"X:\SamplePacks").unwrap(), PathBuf::from(r"X:\SamplePacks"));
        assert!(existing_path(r"X:\SamplePacks\..\Secret").is_err());
        assert!(existing_path("SamplePacks").is_err());
    }

    #[test]
    fn share_paths_are_validated_without_assuming_the_http_host() {
        assert_eq!(validate("http://10.242.0.1:8787", r"\\10.242.0.1\Samples", "s").unwrap(),
            (r"\\10.242.0.1\Samples".into(), "S:".into(), PathBuf::from(r"S:\")));
        assert_eq!(validate("http://10.242.0.1:8787", r"\\zimaos\DATA\Media\Samples", "L").unwrap(),
            (r"\\zimaos\DATA".into(), "L:".into(), PathBuf::from(r"L:\Media\Samples")));
        for path in [r"\\10.242.0.1\C$", r"\\10.242.0.1\..", r"\\10.242.0.1\Samples\..", r"\\bad';evil\Samples"] {
            assert!(validate("http://10.242.0.1:8787", path, "S").is_err(), "{path}");
        }
        assert!(validate("http://10.242.0.1:8787", r"\\10.242.0.1\Samples", "C").is_err());
        assert!(validate("ftp://zimaos", r"\\zimaos\Samples", "S").is_err());
    }
}
