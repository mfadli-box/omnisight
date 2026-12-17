import { z } from "zod";

const byteLength = (value: string) => new TextEncoder().encode(value).length;

const requiredName = (label: string) => z.string().trim().min(1, `${label} wajib diisi.`)
  .refine((value) => byteLength(value) <= 160 && !/\p{Cc}/u.test(value), `${label} terlalu panjang atau berisi karakter kontrol.`);

const companyFields = z.object({
  code: z.string().trim().regex(/^[a-z0-9._-]{1,32}$/i, "Gunakan 1–32 huruf, angka, titik, garis bawah, atau tanda hubung."),
  name: requiredName("Nama perusahaan"),
});

const hrisMessage = "Masukkan URL HRIS HTTPS yang valid.";
const hrisUrl = z.url({ protocol: /^https$/, error: hrisMessage }).max(2048, "URL HRIS maksimal 2.048 karakter.");

const adminFields = z.object({
  admin_username: z.string().trim().regex(/^[a-z0-9._-]{1,64}$/i, "Gunakan 1–64 huruf, angka, titik, garis bawah, atau tanda hubung.")
    .refine((username) => username.toLowerCase() !== "root", "Pilih nama pengguna administrator selain root."),
  admin_name: requiredName("Nama lengkap administrator"),
  admin_password: z.string().refine((value) => {
    const bytes = byteLength(value);
    return bytes >= 12 && bytes <= 1024;
  }, "Gunakan kata sandi dengan panjang 12 sampai 1.024 byte."),
});

export const platformTenantSuperAdminSchema = adminFields.strict().extend({ company_id: z.uuid() });

export const platformCompanyCreateSchema = companyFields.extend({
  ...adminFields.shape,
  hris_url: z.union([z.literal(""), hrisUrl], hrisMessage).optional(),
});

export const platformCompanyUpdateSchema = companyFields.partial().strict().extend({
  company_id: z.uuid(),
  hris_url: hrisUrl.nullable().optional(),
  is_active: z.boolean().optional(),
});
