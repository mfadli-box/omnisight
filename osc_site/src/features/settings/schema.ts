import { z } from "zod";
import { ApiError } from "@/lib/api-client";

const baseRecord = z.object({
  is_active: z.boolean(),
  created_at: z.iso.datetime({ offset: true }),
  updated_at: z.iso.datetime({ offset: true }),
});

export const companySchema = baseRecord.extend({
  company_id: z.guid(),
  company_code: z.string(),
  company_name: z.string(),
  hris_link: z.string().nullable(),
});

export const areaSchema = baseRecord.extend({
  area_id: z.guid(),
  company_id: z.guid(),
  area_code: z.string(),
  area_name: z.string(),
});

export const companyListSchema = z.array(companySchema);
export const areaPageSchema = z.object({
  items: z.array(areaSchema),
  page: z.number().int().positive(),
  page_size: z.number().int().positive(),
  total: z.number().int().nonnegative(),
});
export const settingsOptionsSchema = z.object({
  can_create_company: z.boolean(),
  can_update_company: z.boolean(),
  can_create_area: z.boolean(),
  can_update_area: z.boolean(),
  can_export: z.boolean(),
});

const byteLength = (value: string) => new TextEncoder().encode(value).length;
const code = z.string().trim().regex(/^[A-Z0-9][A-Z0-9_-]{0,31}$/i, "Gunakan 1–32 huruf, angka, tanda hubung, atau garis bawah. Awali dengan huruf atau angka.");
const name = z.string().trim().min(1, "Nama wajib diisi.").refine(
  (value) => byteLength(value) <= 160 && !/\p{Cc}/u.test(value),
  "Nama harus terdiri dari maksimal 160 byte teks yang valid.",
);

function validHrisLink(value: string) {
  if (!value) return true;
  if (byteLength(value) > 2048 || !/^https:\/\//i.test(value) || /[?#\\\s\p{Cc}]/u.test(value)) return false;
  try {
    const url = new URL(value);
    return !url.port && !url.username && !url.password &&
      /^(?:[a-z\d](?:[a-z\d-]*[a-z\d])?\.)+[a-z\d-]*[a-z][a-z\d-]*$/i.test(url.hostname) &&
      !/\.(localhost|local)$/i.test(url.hostname) &&
      /^[^@]+$/.test(value.slice("https://".length).split("/")[0]);
  } catch {
    return false;
  }
}

export const companyFormSchema = (currentHrisLink = "") => z.object({
  company_code: code,
  company_name: name,
  hris_link: z.string().trim().refine(
    (value) => value === currentHrisLink || validHrisLink(value),
    "Masukkan URL HTTPS dengan nama domain tanpa kredensial, query, atau fragmen.",
  ),
  is_active: z.boolean(),
});

export const areaFormSchema = z.object({
  area_code: code,
  area_name: name,
  is_active: z.boolean(),
});

export type CompanyRecord = z.infer<typeof companySchema>;
export type AreaRecord = z.infer<typeof areaSchema>;

export function settingsError(error: unknown, subject: "company" | "area", saving = false) {
  if (error instanceof ApiError) {
    if (error.status === 401) return "Sesi berakhir. Silakan masuk kembali.";
    if (error.status === 403) return "Anda tidak memiliki izin untuk tindakan ini di perusahaan aktif.";
    if (error.status === 404) return "Data tidak ditemukan di perusahaan aktif. Muat ulang daftar.";
    if (error.status === 409) return subject === "area"
      ? "Kode area sudah dipakai atau area masih memiliki toko yang beroperasi."
      : "Kode perusahaan sudah digunakan. Gunakan kode lain.";
    if (error.status === 400 || error.status === 422) return subject === "company" && saving
      ? "Periksa data perusahaan. Domain HRIS harus terdaftar pada konfigurasi server."
      : "Periksa kembali data yang dimasukkan.";
  }
  return saving ? "Perubahan gagal disimpan. Silakan coba lagi." : "Data gagal dimuat. Silakan coba lagi.";
}
