BEGIN;
CREATE EXTENSION IF NOT EXISTS btree_gist;
ALTER TABLE trx_rack_unit_assignment
    ADD COLUMN IF NOT EXISTS power_draw_watts integer CHECK (power_draw_watts >= 0),
    ADD COLUMN IF NOT EXISTS weight_kg numeric(12,3) CHECK (weight_kg >= 0);
DO $$ BEGIN
IF NOT EXISTS (SELECT FROM pg_constraint WHERE conrelid='trx_rack_unit_assignment'::regclass AND conname='am02_no_overlap') THEN
ALTER TABLE trx_rack_unit_assignment
    ADD CONSTRAINT am02_within_frame CHECK (start_u_position + u_height - 1 <= 42),
    ADD CONSTRAINT am02_single_location UNIQUE (asset_id),
    ADD CONSTRAINT am02_no_overlap EXCLUDE USING gist
        (rack_id WITH =, int4range(start_u_position, start_u_position + u_height) WITH &&);
END IF;
END $$;
COMMIT;
