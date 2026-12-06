import { z } from "zod";
import { displayText } from "./hardware.schema";

const edc = z.object({
  id: z.guid(), bank_name: displayText, edc_model: displayText, is_active: z.boolean(),
  connect_target: displayText.nullable(), connection_type: displayText,
  mid_code: displayText, tid_code: displayText,
});
const player = z.object({
  id: z.guid(), pc_brand: displayText, pc_serial_number: displayText, rental_status: displayText,
  tv_unit_count: z.number().int().nonnegative(),
  tv1_brand: displayText.nullable(), tv1_serial_number: displayText.nullable(),
  tv2_brand: displayText.nullable(), tv2_serial_number: displayText.nullable(),
});
export const storeAssetsSchema = z.array(z.object({
  store: z.object({ id: z.guid(), name: displayText, code: displayText }),
  edc: z.array(edc), digisign: z.array(player),
  pos: z.array(z.object({ id: z.guid(), slot: displayText, model: displayText, ram: displayText, printer: displayText })),
  telephony: z.array(z.object({ id: z.guid(), ip: z.string(), type: displayText })),
  accounts: z.array(z.object({ type: displayText, count: z.number().int().nonnegative() })),
  health: z.array(z.object({
    equipment_id: z.guid(), kind: z.enum(["POS_PC", "PRINTER", "SCANNER", "EDC"]),
    status: z.enum(["ONLINE", "OFFLINE"]), checked_at: z.iso.datetime({ offset: true }),
    ticket_number: z.string().nullable(),
  })),
}));
export type StoreAssets = z.infer<typeof storeAssetsSchema>[number];
