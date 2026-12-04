//! Metadata berada pada awal dokumen. Markdown asli dikirim secara utuh.
use serde_json::Value;

pub fn metadata(markdown: &str) -> Option<Value> {
    let header = markdown.trim_start_matches('\u{feff}').trim_start();
    let json = if let Some(fenced) = header.strip_prefix("```json") {
        let body = fenced
            .strip_prefix("\r\n")
            .or_else(|| fenced.strip_prefix('\n'))?;
        let end = body
            .match_indices("\n```")
            .find(|(i, _)| {
                body[i + 4..]
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
            })?
            .0;
        serde_json::from_str(&body[..end]).ok()?
    } else {
        let mut stream = serde_json::Deserializer::from_str(header).into_iter::<Value>();
        let value = stream.next()?.ok()?;
        if !header[stream.byte_offset()..]
            .split('\n')
            .next()?
            .trim()
            .is_empty()
        {
            return None;
        }
        value
    };
    json.is_object().then_some(json)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extracts_only_leading_object() {
        for text in [
            "\u{feff}{\"a\":1}\n# Isi",
            "```json\r\n{\r\n\"a\":1}\r\n```\r\n# Isi",
        ] {
            assert_eq!(metadata(text), Some(serde_json::json!({"a":1})));
        }
        for text in ["[]", "# Isi\n{}", "{}typo", "```json\n{}\n# Isi"] {
            assert!(metadata(text).is_none());
        }
    }
}
