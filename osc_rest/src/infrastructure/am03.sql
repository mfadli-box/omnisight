-- Target lama tetap dapat dibaca. Penulisan baru harus merujuk slot POS di toko yang sama.
BEGIN;
-- Pulihkan alias slot pada data sebelum migrasi bila slot tujuan tersedia di toko yang sama.
UPDATE dat_store_edc e SET connect_target=p.pos_slot
FROM dat_store_pos p
WHERE p.store_id=e.store_id AND p.pos_slot=CASE e.connect_target
    WHEN 'CASHIER 1' THEN 'c1_pos' WHEN 'SS' THEN 'ss_pos' END
AND NOT EXISTS (SELECT FROM dat_store_pos exact
                WHERE exact.store_id=e.store_id AND exact.pos_slot=e.connect_target);
DO $$ BEGIN
IF NOT EXISTS (SELECT FROM pg_constraint WHERE conrelid='dat_store_edc'::regclass AND conname='am03_edc_pos_slot') THEN
ALTER TABLE dat_store_edc ADD CONSTRAINT am03_edc_pos_slot
    FOREIGN KEY (store_id, connect_target) REFERENCES dat_store_pos (store_id, pos_slot)
    ON UPDATE CASCADE ON DELETE SET NULL (connect_target) NOT VALID;
END IF;
END $$;
CREATE INDEX IF NOT EXISTS am03_edc_store_tid ON dat_store_edc (store_id, tid_code);
CREATE INDEX IF NOT EXISTS am03_edc_store_mid ON dat_store_edc (store_id, mid_code);
CREATE INDEX IF NOT EXISTS am03_digisign_store ON dat_store_digisign (store_id);
COMMIT;
