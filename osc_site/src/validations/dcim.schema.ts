import { z } from "zod";

const unit = z.int().min(1).max(42);
const watts = z.int().nonnegative();
const kg = z.number().nonnegative();
const name = z.string().min(1).transform(s => s.replace(/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/gi, "[referensi]"));

export const rackList = z.array(z.object({ rack_id: z.guid(), rack_name: name }));
export const moveSchema = z.strictObject({
  start_u_position: unit, u_height: unit, power_draw_watts: watts, weight_kg: kg,
}).refine(p => p.start_u_position + p.u_height <= 43);
const placement = z.object({
  asset_id: z.guid(), asset_name: name, start_u_position: unit, u_height: unit,
  power_draw_watts: watts.nullable(), weight_kg: kg.nullable(),
});
export const rackMap = z.object({
  rack_id: z.guid(), total_power_watts: watts, max_power_watts: watts,
  missing_power_count: watts, slots: z.array(z.object({ unit, placement: placement.nullable() })).max(42),
});
export type Placement = z.infer<typeof placement>;
export type RackMap = z.infer<typeof rackMap>;
