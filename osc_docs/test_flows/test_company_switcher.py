def test_bff_switches_company_with_new_login(qa):
    company_a = qa.company("company_a")
    company_b = qa.company("company_b")
    assert company_a != company_b

    try:
        response = qa.bff(
            "login", {"companyId": company_a, **qa.credentials("company_a")}
        )
        qa.expect_cookie_session(response, company_a)

        # Kontrak BFF menentukan company refresh dari sesi yang aktif.
        response = qa.bff("refresh", {"companyId": company_b})
        qa.expect_cookie_session(response, company_a)
    finally:
        qa.finish_bff_session()

    try:
        response = qa.bff(
            "login", {"companyId": company_b, **qa.credentials("company_b")}
        )
        qa.expect_cookie_session(response, company_b)
        qa.expect_cookie_session(qa.bff("refresh", {}), company_b)
    finally:
        qa.finish_bff_session()
