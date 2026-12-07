def test_company_a_session_is_denied_in_company_b(qa):
    # Akun company_a harus hanya mempunyai keanggotaan pada company A.
    company_a = qa.company("company_a")
    company_b = qa.company("company_b")
    assert company_a != company_b
    data, _ = qa.expect_session(qa.login("company_a"), company_a)

    try:
        response = qa.rest("logout", company_b, access=data["access_token"])
        qa.expect_status(response, 403)
        denied = qa.json(response)
        qa.expect_no_tokens(denied)
        assert denied.get("error") == "company_access_denied"
    finally:
        # Logout A membuktikan token masih aktif dan request B tidak menghapusnya.
        qa.expect_status(qa.rest("logout", company_a, access=data["access_token"]), 204)
