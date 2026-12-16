import { z } from "zod";
import { ApiError } from "@/lib/api-client";

export const storeCodePattern = /^[A-Z0-9][A-Z0-9_-]{0,31}$/;
export const storeStatus = z.enum(["ONLINE", "OFFLINE", "MAINTENANCE"]);
const id = z.guid();
const optionalText = z.string().nullable();
const ip = z.union([z.ipv4(), z.ipv6()]);

const store = z.object({
  store_code: z.string().regex(storeCodePattern), company_id: id, area_id: id,
  area_code: z.string(), area_name: z.string(), store_name: z.string(), ip_address: ip.nullable(),
  phone_type: optionalText, phone_number: optionalText, phone_imei: optionalText, status: storeStatus,
  created_at: z.iso.datetime({ offset: true }), updated_at: z.iso.datetime({ offset: true }),
});

export const storePageSchema = z.object({
  items: z.array(store), page: z.number().int().positive(), page_size: z.number().int().positive(),
  total: z.number().int().nonnegative(),
});

export const storeOptionsSchema = z.object({
  areas: z.array(z.object({ id, code: z.string(), name: z.string() })),
  can_create: z.boolean(), can_update: z.boolean(), can_export: z.boolean(), can_export_digisign: z.boolean(),
});

const pos = z.object({
  pos_id: id, pos_type: z.enum(["SS", "C1", "C2"]), hardware_model: z.string(),
  ram_capacity: optionalText, printer_model: optionalText, release_year: z.number().int().nullable(),
});
const account = z.object({
  account_id: id, account_type: z.enum(["SHOPEE_FOOD", "GMAIL", "GRAB_MERCHANT", "GOBIZ"]),
  username: z.string(), phone_number: optionalText, sid: optionalText, mid: optionalText, merchant_uuid: id.nullable(),
});
const edc = z.object({
  edc_id: id, bank_name: z.enum(["BCA", "MDR", "BRI"]), edc_model: z.string(),
  connection_type: z.enum(["LAN", "H2H"]), connected_to: optionalText, mid: optionalText, tid: z.string(),
});
const digisign = z.object({
  ds_id: id, pc_model: z.string(), pc_serial_number: optionalText, is_rented: z.boolean(), tv_count: z.number().int(),
  tv_units: z.array(z.object({ brand: z.string(), serial_number: z.string() })),
});

export const storeDetailSchema = store.extend({
  pos: z.array(pos), accounts: z.array(account), edc: z.array(edc), digisign: digisign.nullable(),
});

const text = (limit: number) => z.string().trim().refine((value) =>
  new TextEncoder().encode(value).length <= limit && !/[\u0000-\u001f\u007f-\u009f]/u.test(value),
  `Gunakan maksimal ${limit} byte dan karakter yang dapat dicetak.`,
);

export const storeFormSchema = z.object({
  store_code: z.string().trim().regex(storeCodePattern, "Gunakan 1–32 huruf kapital, angka, garis bawah, atau tanda hubung."),
  store_name: text(160).refine(Boolean, "Nama toko wajib diisi."),
  area_id: z.guid("Pilih area dari daftar."),
  ip_address: z.union([ip, z.literal("")], "Masukkan alamat IPv4 atau IPv6 yang valid."),
  phone_type: text(128), phone_number: text(128),
  phone_imei: z.string().regex(/^(?:[0-9]{15})?$/, "IMEI harus berisi 15 digit."),
  status: storeStatus,
});

export type Store = z.infer<typeof store>;
export type StoreArea = z.infer<typeof storeOptionsSchema>["areas"][number];
export type StoreStatus = z.infer<typeof storeStatus>;
export type StoreFormValues = z.infer<typeof storeFormSchema>;
export type Pos = z.infer<typeof pos>;
export type MerchantAccount = z.infer<typeof account>;
export type Edc = z.infer<typeof edc>;
export type Digisign = z.infer<typeof digisign>;

export function cmdbError(error: unknown) {
  if (error instanceof ApiError) {
    if (error.status === 401) return "Sesi berakhir. Masuk kembali untuk melanjutkan.";
    if (error.status === 403) return "Akses ditolak untuk perusahaan, area, atau tindakan ini.";
    if (error.status === 404) return "Toko tidak ditemukan atau berada di luar area yang dapat Anda akses.";
    if (error.status === 409) return "Kode toko sudah digunakan.";
    if (error.status === 400 || error.status === 422) return "Periksa data toko dan pilihan area.";
  }
  return "Data CMDB gagal dimuat. Silakan coba lagi.";
}
