-- Target lama tetap dapat dibaca. Penulisan baru harus merujuk slot POS di toko yang sama.
BEGIN;
ALTER TABLE dat_store_edc ADD CONSTRAINT am03_edc_pos_slot
    FOREIGN KEY (store_id, connect_target) REFERENCES dat_store_pos (store_id, pos_slot)
    ON UPDATE CASCADE ON DELETE SET NULL (connect_target) NOT VALID;
CREATE INDEX am03_edc_store_tid ON dat_store_edc (store_id, tid_code);
CREATE INDEX am03_edc_store_mid ON dat_store_edc (store_id, mid_code);
CREATE INDEX am03_digisign_store ON dat_store_digisign (store_id);
COMMIT;
