"""Uji integrasi CMDB toko AM03 pada database uji dan agent lokal."""
import os
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class StoreCMDB(unittest.TestCase):
    def test_relations_and_terminal_mapping(self):
        if os.environ.get('AM03_DISPOSABLE_DATABASE') != 'yes' or not os.environ.get('AM03_TEST_DATABASE_URL'):
            self.skipTest('Memerlukan AM03_DISPOSABLE_DATABASE=yes dan AM03_TEST_DATABASE_URL pada database uji ber-seed dan migrasi AM03')
        sql = r"""
BEGIN;
DO $$
DECLARE s uuid; p uuid; e uuid; n integer;
BEGIN
  SELECT store_id INTO s FROM dat_store ORDER BY store_id LIMIT 1;
  IF s IS NULL THEN RAISE EXCEPTION 'Database uji memerlukan setidaknya satu toko'; END IF;
  INSERT INTO dat_store_pos(store_id,pos_slot,pc_model,ram_capacity,printer_model)
    VALUES(s,'QA-AM03-01','QA','8GB','QA') RETURNING id INTO p;
  INSERT INTO dat_store_edc(store_id,bank_name,edc_model,connection_type,connect_target,mid_code,tid_code)
    VALUES(s,'BCA','QA','LAN','QA-AM03-01','0007','0012') RETURNING id INTO e;
  INSERT INTO dat_store_telephony(store_id,ip_address,phone_type,phone_number)
    VALUES(s,'192.0.2.1','QA','QA') ON CONFLICT (store_id) DO NOTHING;
  INSERT INTO dat_store_account(store_id,account_type,username) VALUES(s,'QA','qa-am03');
  INSERT INTO dat_store_digisign(store_id,pc_brand,pc_serial_number) VALUES(s,'QA','qa-am03');
  SELECT count(*) INTO n FROM dat_store_pos pos
    JOIN dat_store_edc edc ON edc.store_id=pos.store_id AND edc.connect_target=pos.pos_slot
    JOIN dat_store_telephony tel ON tel.store_id=pos.store_id
    JOIN dat_store_account acc ON acc.store_id=pos.store_id AND acc.username='qa-am03'
    JOIN dat_store_digisign dig ON dig.store_id=pos.store_id AND dig.pc_serial_number='qa-am03'
    WHERE pos.id=p AND edc.id=e AND edc.tid_code='0012' AND edc.mid_code='0007';
  IF n <> 1 THEN RAISE EXCEPTION 'Relasi lima tabel atau pemetaan POS tidak konsisten: %', n; END IF;
  UPDATE dat_store_pos SET pos_slot='QA-AM03-02' WHERE id=p;
  IF NOT EXISTS (SELECT 1 FROM dat_store_edc WHERE id=e AND connect_target='QA-AM03-02') THEN
    RAISE EXCEPTION 'Perubahan slot POS tidak diteruskan'; END IF;
  BEGIN
    UPDATE dat_store_edc SET connect_target='QA-AM03-invalid' WHERE id=e;
    RAISE EXCEPTION 'Target POS tidak valid diterima';
  EXCEPTION WHEN foreign_key_violation THEN NULL; END;
  DELETE FROM dat_store_pos WHERE id=p;
  IF NOT EXISTS (SELECT 1 FROM dat_store_edc WHERE id=e AND connect_target IS NULL) THEN
    RAISE EXCEPTION 'Penghapusan POS tidak mengosongkan target'; END IF;
END $$;
ROLLBACK;
"""
        result = subprocess.run(['psql', '-X', '-v', 'ON_ERROR_STOP=1', '-d', os.environ['AM03_TEST_DATABASE_URL']],
                                input=sql, capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_offline_agent_report(self):
        env = os.environ.copy()
        env.setdefault('GOCACHE', '/tmp/omnisight-am03-qa-go-cache')
        result = subprocess.run(['go', 'test', './internal/store', '-run', '^TestWorkerReportAndValidation$', '-count=1'],
                                cwd=ROOT / 'osc_auto', env=env, capture_output=True, text=True, timeout=120)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_auto_ticket_on_offline(self):
        self.skipTest('Endpoint ingest status dan pemicu auto-ticket AM03 belum tersedia; uji end-to-end belum dapat dijalankan')


if __name__ == '__main__':
    unittest.main()
