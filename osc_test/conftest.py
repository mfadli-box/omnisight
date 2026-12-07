"""Fixtures QA yang dipakai bersama dengan suite di osc_docs."""

from pathlib import Path
import sys

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from osc_docs.conftest import qa as qa, qa_config as qa_config  # noqa: E402


@pytest.fixture
def require_profile(qa_config):
    def check(profile):
        if profile not in qa_config:
            pytest.skip(f"not run: profil fixture {profile} belum tersedia")

    return check
