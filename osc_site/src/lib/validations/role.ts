import { z } from "zod";
import { ApiError } from "@/lib/api-client";

const id = z.guid();
export const roleListSchema = z.array(z.object({
  role_id: id,
  company_id: id.nullable(),
  role_code: z.string(),
  role_name: z.string(),
  description: z.string().nullable(),
}));
export type Role = z.infer<typeof roleListSchema>[number];

const permissionSchema = z.object({
  sub_module_id: id,
  can_view: z.boolean(),
  can_create: z.boolean(),
  can_update: z.boolean(),
  can_delete: z.boolean(),
  can_export: z.boolean(),
});
export const permissionListSchema = z.array(permissionSchema);
export type Permission = z.infer<typeof permissionSchema>;
export const roleOptionsSchema = z.object({
  modules: z.array(z.object({
    code: z.string(),
    name: z.string(),
    submodules: z.array(z.object({ id, code: z.string(), name: z.string() })),
  })),
  grantable: permissionListSchema,
  can_create: z.boolean(),
  can_update: z.boolean(),
  can_delete: z.boolean(),
  can_export: z.boolean(),
});
export type RoleOptions = z.infer<typeof roleOptionsSchema>;

const text = (max: number, label: string) => z.string().trim().refine(
  (value) => new TextEncoder().encode(value).length <= max && !/[\u0000-\u001f\u007f-\u009f]/u.test(value),
  `${label} terlalu panjang atau berisi karakter kontrol.`,
);

export const roleFormSchema = z.object({
  role_code: z.string().trim().regex(/^[A-Za-z0-9_]{1,64}$/, "Gunakan 1–64 huruf, angka, atau garis bawah."),
  role_name: text(160, "Nama role").refine(Boolean, "Nama role wajib diisi."),
  description: text(1024, "Deskripsi"),
});
export type RoleFormValues = z.infer<typeof roleFormSchema>;

export function roleError(error: unknown, conflict = "Kode role sudah digunakan.") {
  if (error instanceof ApiError) {
    if (error.status === 401) return "Sesi berakhir. Masuk kembali untuk melanjutkan.";
    if (error.status === 403) return "Izin untuk tindakan ini tidak tersedia pada role dan perusahaan aktif.";
    if (error.status === 404) return "Role atau layanan manajemen role tidak tersedia.";
    if (error.status === 409) return conflict;
    if (error.status === 400 || error.status === 422) return "Periksa kembali data yang akan disimpan.";
  }
  return "Layanan manajemen role tidak dapat dihubungi. Silakan coba lagi.";
}
