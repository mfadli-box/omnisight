use osc_rest::{
    domain::traits::hris_repository::{HrisAuthResult, HrisClient, HrisError},
    infrastructure::hris_client::{parse_hris_response, HrisClientImpl},
};

#[tokio::test]
async fn rejects_private_literal_and_loopback_hosts_before_transport() {
    let gateway = HrisClientImpl::new(
        ["127.0.0.1", "localhost", "ops.localhost", "hris.example"].map(String::from),
    );

    for url in [
        "https://127.0.0.1/login",
        "https://localhost/login",
        "https://ops.localhost/login",
        "https://10.0.0.1/login",
        "https://172.16.0.1/login",
        "https://192.168.0.1/login",
        "https://169.254.0.1/login",
        "https://[::1]/login",
        "https://hris.example.other/login",
        "http://hris.example/login",
        "https://hris.example:8443/login",
    ] {
        assert_eq!(
            gateway
                .verify_credentials(url, "fixture", "not-a-secret")
                .await,
            Err(HrisError::UnsafeEndpoint),
            "{url}"
        );
    }
}

#[test]
fn rejects_entity_declaration_without_resolving_it() {
    let response = br#"<!DOCTYPE auth_response [<!ENTITY fixture "fixture">]>
        <auth_response><status>success</status><employee_id>TEST-01</employee_id></auth_response>"#;
    assert_eq!(
        parse_hris_response(response),
        Err(HrisError::InvalidResponse)
    );
}

#[test]
fn maps_employee_identifier_and_legacy_responses() {
    let response = br#"<auth_response>
        <status>success</status><employee_id>TEST-01</employee_id>
    </auth_response>"#;
    assert_eq!(
        parse_hris_response(response),
        Ok(HrisAuthResult::Accepted {
            employee_id: Some("TEST-01".into())
        })
    );
    assert_eq!(
        parse_hris_response(b"<auth_response><status>failure</status></auth_response>"),
        Ok(HrisAuthResult::Rejected)
    );
    assert_eq!(
        parse_hris_response(b"<auth>allow</auth>"),
        Ok(HrisAuthResult::Accepted { employee_id: None })
    );
    assert_eq!(
        parse_hris_response(b"<auth>deny</auth>"),
        Ok(HrisAuthResult::Rejected)
    );
}

#[test]
fn rejects_ambiguous_or_oversized_responses() {
    for response in [
        b"<auth_response><status>success</status></auth_response>".as_slice(),
        b"<auth_response><status>success</status><status>failure</status><employee_id>TEST-01</employee_id></auth_response>",
        b"<auth_response><status><nested>success</nested></status><employee_id>TEST-01</employee_id></auth_response>",
        b"<!DOCTYPE auth [ ]><auth>allow</auth>",
        b"<auth xmlns='urn:other'>allow</auth>",
        b"<auth>allow<!-- comment -->deny</auth>",
    ] {
        assert_eq!(parse_hris_response(response), Err(HrisError::InvalidResponse));
    }
    assert_eq!(
        parse_hris_response(&vec![b' '; 16 * 1024 + 1]),
        Err(HrisError::InvalidResponse)
    );
}

#[test]
fn parses_namespaced_asmx_without_retaining_employee_information() {
    let allowed = br#"<string xmlns="urn:company">1|---|Nama &amp; unit</string>"#;
    let denied = br#"<string xmlns="urn:company">0|---|NONE</string>"#;
    assert_eq!(
        parse_hris_response(allowed),
        Ok(HrisAuthResult::Accepted { employee_id: None })
    );
    assert_eq!(parse_hris_response(denied), Ok(HrisAuthResult::Rejected));
    assert_eq!(
        parse_hris_response(b"<string>0|---|?</string>"),
        Err(HrisError::InvalidResponse)
    );
}
