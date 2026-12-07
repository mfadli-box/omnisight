def test_hris_outage_requires_and_accepts_recovery_password(qa):
    # Koneksi HRIS dikonfigurasi dan fixture mengembalikan 503 atau timeout.
    company = qa.company("recovery")
    response = qa.login("recovery")
    qa.expect_status(response, 200)
    challenge = qa.json(response)
    qa.expect_no_tokens(challenge)
    assert challenge.get("status") == "recovery_required"
    assert challenge.get("notice") == "recovery_mode"

    data, claims = qa.expect_session(qa.login("recovery", recovery=True), company)
    try:
        assert data.get("notice") == "recovery_mode"
        assert claims.get("recovery") is True
        qa.expect_audit(
            company, claims, {("hris", "unavailable"), ("recovery", "FALLBACK_USED")}
        )
    finally:
        qa.expect_status(qa.rest("logout", company, access=data["access_token"]), 204)
