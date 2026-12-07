import pytest


def test_hris_rejects_xml_with_doctype(qa):
    # HRIS fixture mengirim DOCTYPE inert. Tes tidak menyertakan entitas eksternal.
    response = qa.login("hris_dtd", recovery=True)
    qa.expect_status(response, 500)
    denied = qa.json(response)
    qa.expect_no_tokens(denied)
    assert denied == {"error": "authentication_error"}


@pytest.mark.parametrize("section", ["hris_loopback", "hris_private_ip"])
def test_hris_blocks_disallowed_endpoint_configuration(qa, section):
    # Endpoint HRIS sudah ditetapkan pada tenant fixture.
    # Skrip hanya menghubungi endpoint login OmniSight.
    response = qa.login(section, recovery=True)
    qa.expect_status(response, 403)
    denied = qa.json(response)
    qa.expect_no_tokens(denied)
    assert denied == {"error": "hris_policy_denied"}
