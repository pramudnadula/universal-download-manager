//! Turns names suggested by servers, browsers or plugins into safe file names.

use std::path::{Component, Path, PathBuf};

const MAX_BYTES: usize = 200;

/// Returns one safe file name on every supported system. Never returns a path.
pub fn safe_file_name(suggested: &str) -> String {
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .filter(|c| !is_hidden_control(*c))
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    // Leading dots hide files; Windows drops trailing dots and spaces.
    let trimmed = cleaned.trim().trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']).trim();
    let mut name = if trimmed.is_empty() { "download".to_string() } else { trimmed.to_string() };
    if is_windows_reserved(&name) {
        name.insert(0, '_');
    }
    shorten(&name)
}

/// A file name, without an ending, from the title of a page or video.
pub fn from_title(title: &str) -> Option<String> {
    let words = title.replace(['/', '\\'], " ");
    let short: String = words.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect();
    short.chars().any(char::is_alphanumeric).then(|| safe_file_name(&short))
}

/// Control characters, plus text-direction marks that can disguise an extension.
fn is_hidden_control(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

fn is_windows_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'))
}

fn shorten(name: &str) -> String {
    if name.len() <= MAX_BYTES {
        return name.to_string();
    }
    let (stem, ext) = split_extension(name);
    let mut cut = MAX_BYTES - ext.len();
    while !stem.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}{ext}", stem[..cut].trim_end_matches(['.', ' ']))
}

/// Splits `movie.mp4` into `movie` and `.mp4`. Very long endings are not extensions.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 && name.len() - i <= 16 => name.split_at(i),
        _ => (name, ""),
    }
}

/// `report.pdf`, then `report (1).pdf`, `report (2).pdf` and so on.
pub fn numbered(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_string();
    }
    let (stem, ext) = split_extension(name);
    format!("{stem} ({n}){ext}")
}

/// Joins a relative path to a download folder and refuses anything that leaves it.
pub fn resolve_inside(root: &Path, relative: &str) -> Option<PathBuf> {
    let rel = Path::new(relative);
    if relative.is_empty() || relative.contains('\\') || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let full = root.join(rel);
    // An existing link inside the folder must not lead out of it.
    let parent = full.parent()?;
    let real_root = root.canonicalize().ok()?;
    let mut existing = parent;
    while !existing.exists() {
        existing = existing.parent()?;
    }
    existing.canonicalize().ok()?.starts_with(&real_root).then_some(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_names() {
        assert_eq!(from_title(" AC/DC:  Live \n 2026 ").as_deref(), Some("AC DC_ Live 2026"));
        assert_eq!(from_title("../../etc/passwd").as_deref(), Some("etc passwd"));
        assert_eq!((from_title(" - "), from_title("")), (None, None));
        assert!(from_title(&"é".repeat(500)).unwrap().len() <= 200);
    }

    #[test]
    fn strips_paths_and_unsafe_characters() {
        for (input, want) in [
            ("../../etc/passwd", "passwd"),
            ("C:\\Windows\\evil.exe", "evil.exe"),
            ("a:b?.txt", "a_b_.txt"),
            (".bashrc", "bashrc"),
            ("..", "download"),
            ("", "download"),
            ("name. . ", "name"),
            ("NUL.txt", "_NUL.txt"),
            ("com1", "_com1"),
            ("console.log", "console.log"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"),
            ("සිංහල.pdf", "සිංහල.pdf"),
        ] {
            assert_eq!(safe_file_name(input), want, "{input:?}");
        }
    }

    #[test]
    fn long_names_keep_their_extension() {
        let n = safe_file_name(&format!("{}.tar", "é".repeat(400)));
        assert!(n.len() <= MAX_BYTES && n.ends_with("é.tar"));
        assert!(safe_file_name(&"x".repeat(900)).len() <= MAX_BYTES);
    }

    #[test]
    fn numbering() {
        assert_eq!(numbered("a.zip", 0), "a.zip");
        assert_eq!(numbered("a.zip", 2), "a (2).zip");
        assert_eq!(numbered("README", 1), "README (1)");
    }

    #[test]
    fn stays_inside_the_folder() {
        let root = std::env::temp_dir().join(format!("udm-names-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        assert!(resolve_inside(&root, "sub/a.txt").is_some());
        assert!(resolve_inside(&root, "new/deeper/a.txt").is_some());
        for bad in ["", "../a", "sub/../../a", "/etc/passwd", "a\\b"] {
            assert!(resolve_inside(&root, bad).is_none(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/", root.join("link")).unwrap();
            assert!(resolve_inside(&root, "link/a.txt").is_none());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
