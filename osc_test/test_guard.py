"""Pemeriksaan defensif atas penolakan input dan akses di fixture OmniSight."""

import pytest

from osc_docs.conftest import require

from osc_test.test_flows import bff_metrics, bff_recovery, signed_sample


def test_hris_policy_rejects_unlisted_host(qa):
    # Tenant fixture memakai nama domain cadangan yang tidak ada di allowlist.
    response = qa.login("hris_unlisted", recovery=True)
    qa.expect_status(response, 403)
    require(qa.json(response) == {"error": "hris_policy_denied"}, "Kode penolakan HRIS berbeda")


def test_hris_parser_rejects_inert_doctype(qa, require_profile):
    # Fixture menyajikan DOCTYPE inert tanpa resolusi file atau jaringan tambahan.
    require_profile("hris_dtd")
    response = qa.login("hris_dtd", recovery=True)
    qa.expect_status(response, 500)
    require(
        qa.json(response) == {"error": "authentication_error"},
        "Respons parser bukan error generik",
    )


def test_recovery_scope_refuses_other_company(qa):
    company_a = qa.company("recovery")
    company_b = qa.company("company_b")
    require(company_a != company_b, "Fixture memerlukan dua company berbeda")
    data, _ = qa.expect_session(qa.login("recovery", recovery=True), company_a)
    try:
        for company, expected in [(company_a, 200), (company_b, 403)]:
            response = qa.request(
                "GET", f"{qa.rest_base()}/api/v1/telemetry/metrics",
                headers={"Authorization": f"Bearer {data['access_token']}", "X-Company-ID": company},
            )
            qa.expect_status(response, expected)
        qa.expect_encrypted_session(bff_recovery(qa, "recovery"))
        try:
            qa.expect_status(bff_metrics(qa, company=company_b), 403)
            qa.expect_status(bff_metrics(qa, company=company_a), 200)
        finally:
            qa.expect_status(qa.bff("logout", {}), 200)
    finally:
        qa.expect_status(qa.rest("logout", company_a, access=data["access_token"]), 204)


def test_username_with_apostrophe_is_matched_as_data(qa):
    profile = "quoted_username"
    company = qa.company(profile)
    require("'" in qa.value("username", profile), "Fixture harus memuat apostrof di nama pengguna")
    data, _ = qa.expect_session(qa.login(profile, recovery=True), company)
    try:
        credentials = qa.credentials(profile)
        credentials["username"] = credentials["username"].replace("'", "")
        credentials["recovery_password"] = qa.value("recovery_password", profile)
        qa.expect_status(qa.rest("login", company, payload=credentials), 401)
    finally:
        qa.expect_status(qa.rest("logout", company, access=data["access_token"]), 204)


@pytest.mark.parametrize("scenario", ["missing_signature", "invalid_signature", "expired", "duplicate"])
def test_telemetry_refuses_unauthorized_requests(qa, scenario):
    body, headers = signed_sample(qa, age=301 if scenario == "expired" else 0)
    if scenario == "missing_signature":
        headers.pop("X-Signature")
    elif scenario == "invalid_signature":
        headers["X-Signature"] = "0" * 64
    elif scenario == "duplicate":
        qa.expect_status(qa.post(qa.telemetry_url(), data=body, headers=headers), 200)
    qa.expect_status(qa.post(qa.telemetry_url(), data=body, headers=headers), 401)
