def test_hris_xml_login_creates_jwt_and_audit(qa):
    # Tenant ini memakai HRIS fixture yang mengembalikan <auth>allow</auth>.
    company = qa.company("company_a")
    data, claims = qa.expect_session(qa.login("company_a"), company)

    try:
        assert data.get("notice") is None
        assert claims.get("recovery") is False
        qa.expect_audit(company, claims, {("hris", "accepted")})
    finally:
        qa.expect_status(qa.rest("logout", company, access=data["access_token"]), 204)
