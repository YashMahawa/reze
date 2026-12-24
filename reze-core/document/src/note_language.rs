//! The languages a note declares in its front matter (`lang:` or
//! `language:`, one tag or a list), as every app reads them: spelling
//! dictionaries and English-only grammar rules follow them.

pub fn declared(text: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return Vec::new();
    };
    let front = rest.split("\n---").next().unwrap_or("");
    front
        .lines()
        .find_map(|line| line.strip_prefix("lang:").or_else(|| line.strip_prefix("language:")))
        .map(|value| {
            value
                .trim()
                .trim_matches(['[', ']'])
                .split(',')
                .map(|tag| tag.trim().trim_matches(['"', '\'']).to_owned())
                .filter(|tag| !tag.is_empty() && tag.len() <= 16)
                .collect()
        })
        .unwrap_or_default()
}

/// Whether English is among `languages` (`en`, `en_GB`, `en-US`, …).
pub fn includes_english(languages: &[String]) -> bool {
    languages.iter().any(|tag| tag.to_ascii_lowercase().starts_with("en"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_one_tag_or_a_list() {
        assert_eq!(declared("---\nlang: de\n---\nText"), ["de"]);
        assert_eq!(declared("---\r\ntitle: x\r\nlanguage: [en_GB, 'fr']\r\n---\r\n"), ["en_GB", "fr"]);
        assert!(declared("lang: de\n").is_empty());
        assert!(includes_english(&declared("---\nlang: [fr, en-US]\n---\n")));
        assert!(!includes_english(&declared("---\nlang: de\n---\n")));
    }
}
