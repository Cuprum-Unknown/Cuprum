use crate::sources::normalize_guid;
pub fn mod_key(guid: Option<&str>, dll_stems: &[&str]) -> Option<String> {
    if let Some(guid) = guid {
        let guid = normalize_guid(guid);
        if !guid.is_empty() {
            return Some(format!("guid:{guid}"));
        }
    }
    let stem = dll_stems.iter().map(|stem| key_stem(stem)).min()?;
    if stem.is_empty() {
        return None;
    }
    Some(format!("dll:{stem}"))
}

fn key_stem(stem: &str) -> String {
    let stem = stem.trim();
    if stem.to_ascii_lowercase().ends_with(".dll") {
        return stem[..stem.len() - 4].to_lowercase();
    }
    stem.to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mod_key_prefers_a_normalized_guid() {
        assert_eq!(
            mod_key(Some("{A.B}"), &["zed"]),
            Some("guid:a.b".to_owned())
        );
        assert_eq!(
            mod_key(None, &["Zed", "ScavLib.dll"]),
            Some("dll:scavlib".to_owned())
        );
        assert_eq!(mod_key(None, &[]), None);
    }
}
