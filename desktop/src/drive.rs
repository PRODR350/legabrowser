//! Monte un partage SMB du même serveur sans copier la bibliothèque sur le PC.

use crate::files;
use anyhow::{ensure, Result};
use std::path::PathBuf;
use std::process::{Command, Stdio};

pub fn validate(server: &str, share: &str, letter: &str) -> Result<(String, String)> {
    let origin = files::origin(server).ok_or_else(|| anyhow::anyhow!("Adresse du serveur invalide"))?;
    let authority = origin.split_once("://").unwrap().1;
    let host = authority.split(':').next().unwrap_or("");
    ensure!(!host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')),
        "Utilise le nom DNS ou l'adresse IPv4 du serveur");
    let parts: Vec<_> = share.strip_prefix(r"\\").unwrap_or("").split('\\').collect();
    ensure!(parts.len() == 2 && parts[0].eq_ignore_ascii_case(host),
        "Le partage SMB doit être sur le même serveur que LegaBrowser");
    ensure!(parts[1].len() >= 2 && parts[1] != ".."
        && parts[1].bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')),
        "Nom du partage SMB invalide");
    let drive = letter.trim_end_matches(':').to_ascii_uppercase();
    ensure!(drive.len() == 1 && drive.as_bytes()[0].is_ascii_uppercase() && !matches!(drive.as_str(), "A" | "B" | "C"),
        "Choisis une lettre de disque entre D et Z");
    Ok((format!(r"\\{}\{}", parts[0], parts[1]), format!("{drive}:")))
}

#[cfg(windows)]
pub fn mount(server: &str, share: &str, letter: &str) -> Result<PathBuf> {
    use std::os::windows::process::CommandExt;
    let (remote, drive) = validate(server, share, letter)?;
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
    ensure!(root.is_dir(), "Le disque a été monté mais son dossier est inaccessible");
    Ok(root)
}

#[cfg(not(windows))]
pub fn mount(_: &str, _: &str, _: &str) -> Result<PathBuf> {
    anyhow::bail!("Le montage de disque est disponible sur Windows uniquement")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_share_on_the_configured_server_is_accepted() {
        assert_eq!(validate("http://10.242.0.1:8787", r"\\10.242.0.1\Samples", "s").unwrap(),
            (r"\\10.242.0.1\Samples".into(), "S:".into()));
        for path in [r"\\other\Samples", r"\\10.242.0.1\C$", r"\\10.242.0.1\Samples\nested", r"\\10.242.0.1\.."] {
            assert!(validate("http://10.242.0.1:8787", path, "S").is_err(), "{path}");
        }
        assert!(validate("http://10.242.0.1:8787", r"\\10.242.0.1\Samples", "C").is_err());
        assert!(validate("http://bad';evil:8787", r"\\bad';evil\Samples", "S").is_err());
    }
}
