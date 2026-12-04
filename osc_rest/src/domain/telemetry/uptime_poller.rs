#[derive(Default, Debug)]
pub(crate) struct Observation {
    pub available: bool,
    pub http_status: Option<i32>,
    pub ssl_days: Option<i32>,
}

pub(crate) fn certificate_alert(
    days: Option<i32>,
    warn: i32,
    critical: i32,
) -> Option<&'static str> {
    match days {
        Some(d) if d <= critical => Some("CERT_CRITICAL"),
        Some(d) if d <= warn => Some("CERT_WARNING"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_certificate_at_configured_boundaries() {
        assert_eq!(certificate_alert(Some(31), 30, 7), None);
        assert_eq!(certificate_alert(Some(30), 30, 7), Some("CERT_WARNING"));
        assert_eq!(certificate_alert(Some(7), 30, 7), Some("CERT_CRITICAL"));
        assert_eq!(certificate_alert(None, 30, 7), None);
    }
}
