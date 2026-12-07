use serde_json::{Map, Value};

const REDACTED: &str = "[REDACTED]";

/// Preserve the shape of a JSON body without retaining credentials or free text.
pub fn redact_json(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut output = Map::new();
            let mut other_fields = Vec::new();
            for (key, value) in fields {
                let normalized: String = key
                    .bytes()
                    .filter(u8::is_ascii_alphanumeric)
                    .map(|byte| char::from(byte.to_ascii_lowercase()))
                    .collect();
                if let Some(label) = sensitive_label(&normalized) {
                    output.insert(label.into(), Value::from(REDACTED));
                } else if let Some(label) = structural_label(&normalized) {
                    output.insert(label.into(), redact_json(value));
                } else {
                    // Nama field bebas juga dapat memuat rahasia.
                    other_fields.push(redact_json(value));
                }
            }
            if !other_fields.is_empty() {
                output.insert("_other_fields".into(), Value::Array(other_fields));
            }
            Value::Object(output)
        }
        Value::Array(values) => Value::Array(values.into_iter().map(redact_json).collect()),
        Value::Null => Value::Null,
        _ => Value::from(REDACTED),
    }
}

fn sensitive_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "password" => "password",
        "backuppassword" => "backup_password",
        "recoverypassword" => "recovery_password",
        "token" => "token",
        "accesstoken" => "access_token",
        "refreshtoken" => "refresh_token",
        "challengetoken" => "challenge_token",
        "jwt" => "jwt",
        "secret" => "secret",
        "totpcode" | "totp" => "totp_code",
        "code" | "otp" | "mfacode" => "code",
        "authorization" => "authorization",
        "cookie" | "setcookie" => "cookie",
        "apikey" => "api_key",
        "privatekey" => "private_key",
        key if key.contains("password")
            || key.contains("token")
            || key.contains("secret")
            || key.contains("credential") =>
        {
            "credential"
        }
        _ => return None,
    })
}

fn structural_label(key: &str) -> Option<&'static str> {
    Some(match key {
        "data" => "data",
        "items" => "items",
        "user" => "user",
        "metadata" => "metadata",
        "details" => "details",
        "request" => "request",
        "response" => "response",
        "userid" => "user_id",
        "companyid" => "company_id",
        "roleids" => "role_ids",
        "status" => "status",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_nested_fields_and_unclassified_text() {
        let redacted = redact_json(json!({
            "data": [{
                "Password": "qa-password",
                "backup_password": "qa-backup",
                "accessToken": "qa-token",
                "TOTP-Code": 987654,
            }],
            "a-qa-dynamic-key": { "jwt": "qa-jwt", "secret": "qa-secret" },
            "message": "qa-unlabelled"
        }));

        for key in ["password", "backup_password", "access_token", "totp_code"] {
            assert_eq!(redacted["data"][0][key], "[REDACTED]");
        }
        assert_eq!(redacted["_other_fields"][0]["jwt"], "[REDACTED]");
        assert_eq!(redacted["_other_fields"][0]["secret"], "[REDACTED]");
        assert!(!redacted.to_string().contains("qa-"));
        assert!(!redacted.to_string().contains("987654"));
    }
}
