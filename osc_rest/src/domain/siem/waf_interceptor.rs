use serde_json::Value;

pub(crate) fn sensitive(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "private_key",
        "secret",
        "token",
        "encrypted",
    ]
    .iter()
    .any(|part| key.contains(part))
}

pub(crate) fn inspect_json(value: &Value) -> Option<(&'static str, &'static str)> {
    match value {
        Value::String(value) => classify(value),
        Value::Array(items) => items.iter().find_map(inspect_json),
        Value::Object(fields) => fields
            .iter()
            .filter(|(key, _)| !sensitive(key))
            .find_map(|(_, value)| inspect_json(value)),
        _ => None,
    }
}

pub(crate) fn classify(value: &str) -> Option<(&'static str, &'static str)> {
    let value = value.to_ascii_lowercase();
    for (needle, kind, pattern) in [
        ("<!doctype", "XXE_ATTEMPT", "signature matched"),
        ("<!entity", "XXE_ATTEMPT", "entity declaration"),
        ("<script", "XSS_ATTEMPT", "signature matched"),
        ("javascript:", "XSS_ATTEMPT", "script URI scheme"),
    ] {
        if value.contains(needle) {
            return Some((kind, pattern));
        }
    }
    if value.split(['/', '\\']).any(|segment| segment == "..") {
        return Some(("PATH_TRAVERSAL", "parent path segment"));
    }
    let tokens: Vec<_> = value.split_ascii_whitespace().collect();
    if tokens.windows(2).any(|pair| pair == ["union", "select"]) {
        return Some(("SQLI_ATTEMPT", "UNION SELECT"));
    }
    if value.contains('\'')
        && tokens
            .windows(2)
            .any(|pair| matches!(pair[0], "or" | "and") && pair[1].starts_with("1=1"))
    {
        return Some(("SQLI_ATTEMPT", "quoted boolean tautology"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classifies_markup_and_leaves_secret_fields_to_their_handlers() {
        assert_eq!(
            classify("<!DOCTYPE example>"),
            Some(("XXE_ATTEMPT", "signature matched"))
        );
        assert_eq!(
            classify("<script>fixture</script>"),
            Some(("XSS_ATTEMPT", "signature matched"))
        );
        assert_eq!(
            inspect_json(&json!({"password":"<!DOCTYPE example>"})),
            None
        );
        assert_eq!(classify("O'Connor"), None);
    }
}
