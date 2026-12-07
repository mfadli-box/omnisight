import os
import subprocess
from pathlib import Path
from uuid import uuid4

import pytest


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


# Opt-in terpisah agar audit database dapat dijalankan tanpa fixture HRIS.
def test_postgres_membership_and_tenant_indexes():
    if os.environ.get("OMNISIGHT_QA_TENANT_DB") != "1":
        pytest.skip("not run: OMNISIGHT_QA_TENANT_DB belum diaktifkan")

    marker = uuid4().hex
    sql = r"""
BEGIN;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';
SELECT current_setting('server_version') AS server_version;
SELECT 'idx_trx_user_company_user=' ||
       (to_regclass('public.idx_trx_user_company_user') IS NOT NULL)::text,
       'idx_dat_area_company=' ||
       (to_regclass('public.idx_dat_area_company') IS NOT NULL)::text;

DO $$
BEGIN
    IF EXISTS (
        SELECT FROM (VALUES
            ('public.trx_user_company_access'::regclass, 'user_id', NULL),
            ('public.dat_area'::regclass, 'company_id', NULL),
            ('public.trx_summary_daily'::regclass, 'company_id', 'area_id')
        ) AS expected(relation, first_column, second_column)
        WHERE NOT EXISTS (
            SELECT FROM pg_index i
            JOIN pg_class idx ON idx.oid = i.indexrelid
            JOIN pg_am am ON am.oid = idx.relam
            WHERE i.indrelid = expected.relation AND i.indisvalid AND i.indisready
                AND i.indpred IS NULL AND am.amname = 'btree'
                AND pg_get_indexdef(i.indexrelid, 1, true) = expected.first_column
                AND (expected.second_column IS NULL
                    OR (i.indnkeyatts >= 2
                        AND pg_get_indexdef(i.indexrelid, 2, true) = expected.second_column))
        )
    ) THEN
        RAISE EXCEPTION 'Indeks B-tree aktif untuk salah satu pola tenant tidak tersedia';
    END IF;
END $$;
SELECT 'active tenant indexes=3';
INSERT INTO public.dat_company(code, name) VALUES ('qa_a_MARKER', 'QA A')
    RETURNING id AS a \gset
INSERT INTO public.dat_company(code, name) VALUES ('qa_b_MARKER', 'QA B')
    RETURNING id AS b \gset
INSERT INTO public.dat_user(username, display_name) VALUES ('qa_a_MARKER', 'QA A')
    RETURNING id AS user_a \gset
INSERT INTO public.dat_user(username, display_name) VALUES ('qa_b_MARKER', 'QA B')
    RETURNING id AS user_b \gset
INSERT INTO public.trx_user_company_access(user_id, company_id)
    VALUES (:'user_a', :'a'), (:'user_b', :'b');
INSERT INTO public.dat_area(company_id, code, name) VALUES (:'a', 'QA', 'QA A')
    RETURNING id AS area_a \gset
INSERT INTO public.dat_area(company_id, code, name) VALUES (:'b', 'QA', 'QA B')
    RETURNING id AS area_b \gset
INSERT INTO public.trx_summary_daily(company_id, area_id, summary_date, metric_code, metric_value)
    VALUES (:'a', :'area_a', CURRENT_DATE, 'qa', 1), (:'b', :'area_b', CURRENT_DATE, 'qa', 1);

CREATE ROLE qa_MARKER NOLOGIN NOSUPERUSER NOBYPASSRLS;
GRANT SELECT ON public.dat_area, public.trx_summary_daily, public.trx_user_company_access
    TO qa_MARKER;
GRANT SELECT (id) ON public.dat_user TO qa_MARKER;
SET LOCAL ROLE qa_MARKER;
SET LOCAL omnisight.qa_actor = :'user_a';
SET LOCAL omnisight.qa_other_actor = :'user_b';
SET LOCAL omnisight.qa_other_company = :'b';

-- Role QA menguji RLS dan query berbasis keanggotaan tanpa mengubah grant aplikasi.
SET LOCAL omnisight.company_id = '';
DO $$
BEGIN
    IF EXISTS (SELECT FROM public.dat_area)
       OR EXISTS (SELECT FROM public.trx_summary_daily)
       OR EXISTS (SELECT FROM public.trx_user_company_access) THEN
        RAISE EXCEPTION 'Konteks kosong mengembalikan data';
    END IF;
END $$;

SET LOCAL omnisight.company_id = :'a';
DO $$
DECLARE
    actor uuid := current_setting('omnisight.qa_actor')::uuid;
    other_actor uuid := current_setting('omnisight.qa_other_actor')::uuid;
    other_company uuid := current_setting('omnisight.qa_other_company')::uuid;
BEGIN
    IF (SELECT count(*) FROM public.dat_area) <> 1
       OR (SELECT count(*) FROM public.trx_summary_daily) <> 1
       OR (SELECT count(*) FROM public.trx_user_company_access WHERE user_id = actor) <> 1 THEN
        RAISE EXCEPTION 'Kontrol positif company A gagal';
    END IF;
    IF EXISTS (SELECT FROM public.dat_area WHERE company_id = other_company)
       OR EXISTS (SELECT FROM public.trx_summary_daily WHERE company_id = other_company)
       OR EXISTS (
           SELECT FROM public.dat_user u
           JOIN public.trx_user_company_access m ON m.user_id = u.id
           WHERE u.id = other_actor AND m.company_id = other_company
       ) THEN
        RAISE EXCEPTION 'Kueri company A mengembalikan data company B';
    END IF;
END $$;
SELECT 'empty context=0; company A control=1; company B reads=0';

EXPLAIN (ANALYZE, BUFFERS, COSTS OFF)
SELECT company_id FROM public.trx_user_company_access WHERE user_id = :'user_a';
EXPLAIN (ANALYZE, BUFFERS, COSTS OFF)
SELECT code FROM public.dat_area WHERE company_id = :'a';
EXPLAIN (ANALYZE, BUFFERS, COSTS OFF)
SELECT metric_value FROM public.trx_summary_daily
WHERE company_id = :'a' AND area_id = :'area_a' AND summary_date = CURRENT_DATE;

-- Context switch harus memeriksa keanggotaan principal sebelum mengeksekusi kueri data.
SET LOCAL omnisight.company_id = :'b';
DO $$
DECLARE
    actor uuid := current_setting('omnisight.qa_actor')::uuid;
    requested_company uuid := current_setting('omnisight.company_id')::uuid;
BEGIN
    IF EXISTS (
        SELECT FROM public.trx_user_company_access
        WHERE user_id = actor AND company_id = requested_company
    ) OR EXISTS (
        SELECT FROM public.dat_area a
        JOIN public.trx_user_company_access m ON m.company_id = a.company_id
        WHERE m.user_id = actor AND a.company_id = requested_company
    ) OR EXISTS (
        SELECT FROM public.trx_summary_daily d
        JOIN public.trx_user_company_access m ON m.company_id = d.company_id
        WHERE m.user_id = actor AND d.company_id = requested_company
    ) THEN
        RAISE EXCEPTION 'Konteks B dengan principal A menghasilkan data';
    END IF;
END $$;
SELECT 'unauthorized membership=0; membership-scoped area and summary=0';
ROLLBACK;
"""
    result = subprocess.run(
        [
            "docker", "compose", "exec", "-T", "osc_base", "psql",
            "-X", "-w", "-qAt", "-v", "ON_ERROR_STOP=1", "-U", "postgres",
            "-d", "omnisight_db",
        ],
        cwd=Path(__file__).resolve().parents[2],
        input=sql.replace("MARKER", marker),
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    assert "active tenant indexes=3" in result.stdout
    assert "empty context=0; company A control=1; company B reads=0" in result.stdout
    assert "unauthorized membership=0; membership-scoped area and summary=0" in result.stdout
    print(result.stdout)
