import { z } from "zod";

export const displayText = z.string().transform(value =>
  value.replace(/[a-f\d]{8}(?:-[a-f\d]{4}){3}-[a-f\d]{12}/gi, "[referensi]"));

export const storesSchema = z.array(z.object({
  id: z.guid(), label: displayText, sublabel: displayText,
}));

export const inventorySchema = z.object({
  assets: z.array(z.object({
    asset_id: z.guid(), category_name: displayText, asset_name: displayText,
    asset_tag: displayText, serial_number: displayText, status: displayText,
  })),
  pos: z.array(z.object({
    id: z.guid(), pc_model: displayText, pos_slot: displayText, is_active: z.boolean(),
  })),
  telephony: z.array(z.object({
    id: z.guid(), phone_type: displayText, phone_number: displayText,
    phone_imei: displayText.nullable(), is_active: z.boolean(),
  })),
});
export type Inventory = z.infer<typeof inventorySchema>;
export const platforms = ["ShopeeFood", "GoBiz", "GrabMerchant", "Gmail"] as const;
export const accountSchema = z.strictObject({
  account_type: z.enum(platforms),
  username: z.string().trim().min(1, "Isi nama pengguna.").max(100).regex(/^[^\0]+$/),
  password: z.string().min(1, "Isi kata sandi.").refine(
    value => new TextEncoder().encode(value).length <= 4096, "Kata sandi terlalu panjang."),
});
export type Account = z.infer<typeof accountSchema>;
