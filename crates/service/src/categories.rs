use udm_store::CategoryRule;

fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// The first matching rule wins.
pub fn find<'a>(rules: &'a [CategoryRule], name: &str, host: &str) -> Option<&'a CategoryRule> {
    let ext = extension(name);
    rules.iter().find(|r| {
        let p = r.pattern.trim().to_ascii_lowercase();
        !p.is_empty()
            && match r.field.as_str() {
                "extension" => p.split(',').any(|e| e.trim().trim_start_matches('.') == ext),
                "host" => host == p || host.ends_with(&format!(".{p}")),
                "filename" => name.to_lowercase().contains(&p),
                _ => false,
            }
    })
}

pub fn media_kind(name: &str) -> &'static str {
    match extension(name).as_str() {
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "ts" => "video",
        "mp3" | "m4a" | "flac" | "wav" | "ogg" | "opus" | "aac" => "audio",
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "epub" | "csv" | "md" => "document",
        "zip" | "7z" | "rar" | "gz" | "xz" | "bz2" | "tar" | "zst" => "archive",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "heic" | "avif" => "image",
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_matching_rule_wins() {
        let r = |category: &str, field: &str, pattern: &str| CategoryRule {
            category: category.into(),
            destination_id: None,
            field: field.into(),
            pattern: pattern.into(),
        };
        let rules = [
            r("Work", "host", "corp.example"),
            r("Video", "extension", "mp4, .MKV"),
            r("Bills", "filename", "invoice"),
        ];
        let name = |n: &str, h: &str| find(&rules, n, h).map(|c| c.category.clone());
        assert_eq!(name("a.mkv", "x.org").as_deref(), Some("Video"));
        assert_eq!(name("a.mp4", "files.corp.example").as_deref(), Some("Work"));
        assert_eq!(name("a.mp4", "notcorp.example").as_deref(), Some("Video"));
        assert_eq!(name("May Invoice.pdf", "x.org").as_deref(), Some("Bills"));
        assert_eq!(name("a.bin", "x.org"), None);
    }
}
