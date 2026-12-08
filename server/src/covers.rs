//! Image de couverture d'un pack, choisie parmi celles qu'il contient.

use std::path::Path;

/// Pas de SVG : il pourrait porter du script.
const EXT: &[&str] = &["jpg", "jpeg", "png", "webp", "gif", "bmp"];
pub const UPLOAD_LIMIT: usize = 10 * 1024 * 1024;
pub const PERSONAL_PREFIX: &str = "legasplice-cover-";

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXT.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Extension choisie d'après les octets, jamais d'après le nom transmis par le navigateur.
pub fn uploaded_extension(data: &[u8]) -> Option<&'static str> {
    if data.len() < 64 || data.len() > UPLOAD_LIMIT {
        return None;
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") && data.get(12..16) == Some(b"IHDR".as_slice()) {
        Some("png")
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP".as_slice()) {
        Some("webp")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("gif")
    } else if data.starts_with(b"BM") {
        Some("bmp")
    } else {
        None
    }
}

fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// None : trop petite (icône) ou trop lourde pour servir de couverture.
fn score(rel: &str, size: u64) -> Option<i64> {
    if !rel.contains('/') && rel.to_ascii_lowercase().starts_with(PERSONAL_PREFIX) && size >= 64 && size <= UPLOAD_LIMIT as u64 {
        return Some(10_000);
    }
    if !(4 * 1024..=20 * 1024 * 1024).contains(&size) {
        return None;
    }
    let lower = rel.to_lowercase();
    let (folders, file) = lower.rsplit_once('/').unwrap_or(("", &lower));
    let stem = file.rsplit_once('.').map_or(file, |x| x.0);
    let mut score = 0;
    if stem.contains("cover") {
        score += 100;
    }
    if stem.contains("artwork") || stem.split(|c: char| !c.is_alphanumeric()).any(|w| w == "art") {
        score += 60;
    }
    if ["folder", "front", "thumbnail"].iter().any(|w| stem.contains(w)) {
        score += 50;
    }
    // Une image qui porte le nom de son dossier est presque toujours la pochette.
    let parent = plain(folders.rsplit('/').next().unwrap_or(""));
    let name = plain(stem);
    if name.len() >= 3 && !parent.is_empty() && (parent.starts_with(&name) || name.starts_with(&parent)) {
        score += 70;
    }
    if ["readme", "read me", "screenshot", "wallpaper", "tutorial", "install", "license", "how to"].iter().any(|w| stem.contains(w)) {
        score -= 200;
    }
    if folders.split('/').any(|f| f.contains("skin") || f == "gui") {
        score -= 200;
    }
    score -= 10 * folders.split('/').filter(|f| !f.is_empty()).count() as i64;
    Some(score + (size / (100 * 1024)).min(10) as i64)
}

/// Meilleure image parmi des chemins relatifs au pack.
pub fn best<'a>(images: impl IntoIterator<Item = (&'a str, u64)>) -> Option<&'a str> {
    images
        .into_iter()
        .filter_map(|(rel, size)| Some((score(rel, size)?, rel)))
        .filter(|(score, _)| *score > -100)
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(a.1)))
        .map(|x| x.1)
}

pub fn find(dir: &Path) -> String {
    let images: Vec<(String, u64)> = walkdir::WalkDir::new(dir)
        .max_depth(7)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file() && is_image(e.path()))
        .filter_map(|e| {
            let rel = e.path().strip_prefix(dir).ok()?.to_string_lossy().replace('\\', "/");
            Some((rel, e.metadata().ok()?.len()))
        })
        .collect();
    best(images.iter().map(|(r, s)| (r.as_str(), *s))).unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_artwork() {
        let size = 300 * 1024;
        assert_eq!(best([("x/ReadMe.jpg", size), ("x/My Pack/My Pack.png", size)]), Some("x/My Pack/My Pack.png"));
        assert_eq!(best([("Cover.png", size), ("img/photo.jpg", size)]), Some("Cover.png"));
        assert_eq!(best([("ReadMe.jpg", size), ("icon.png", 900)]), None);
        assert!(is_image(Path::new("A.JPG")) && !is_image(Path::new("a.svg")));
        assert_eq!(best([("Cover.png", size), ("legasplice-cover-abcd.webp", 1024)]), Some("legasplice-cover-abcd.webp"));
        assert_eq!(uploaded_extension(&[b'X'; 100]), None);
        let mut png = vec![0; 100];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        assert_eq!(uploaded_extension(&png), Some("png"));
    }
}
