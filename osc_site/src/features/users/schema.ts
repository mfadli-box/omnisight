import { z } from "zod";
import { ApiError } from "@/lib/api-client";

export const userStatusSchema = z.enum(["ACTIVE", "INACTIVE", "SUSPENDED"]);
export type UserStatus = z.infer<typeof userStatusSchema>;

export const statusLabels: Record<UserStatus, string> = {
  ACTIVE: "Aktif",
  INACTIVE: "Non-Aktif",
  SUSPENDED: "Ditangguhkan",
};

const id = z.guid("Pilih data dari daftar yang tersedia.");
const choice = z.union([id, z.literal("")]);
const byteLength = (value: string) => new TextEncoder().encode(value).length;
const text = (max: number, label: string) => z.string().trim().min(1, `${label} wajib diisi.`)
  .refine((value) => byteLength(value) <= max && !/[\u0000-\u001f\u007f-\u009f]/u.test(value),
    `${label} terlalu panjang atau berisi karakter kontrol.`);

const assignment = z.object({ company_id: id, role_id: id });
const assignments = z.array(assignment).max(64).superRefine((items, ctx) => {
  const keys = new Set<string>();
  items.forEach(({ company_id, role_id }, index) => {
    const key = `${company_id}/${role_id}`;
    if (keys.has(key)) ctx.addIssue({ code: "custom", path: [index, "role_id"], message: "Role ini sudah ditambahkan." });
    keys.add(key);
  });
});

const password = z.string().refine((value) => byteLength(value) >= 12 && byteLength(value) <= 1024,
  "Gunakan kata sandi dengan panjang 12 sampai 1.024 byte.");
const userFormSchema = z.object({
  username: text(256, "Username"),
  full_name: text(200, "Nama lengkap"),
  email: z.union([z.email("Alamat email tidak valid.").max(254), z.literal("")]),
  status: userStatusSchema,
  is_hris_user: z.boolean(),
  primary_company_id: choice,
  primary_area_id: choice,
  role_assignments: assignments,
  password: z.union([password, z.literal("")]),
});

export type UserFormValues = z.infer<typeof userFormSchema>;

export function userSchema(activeCompanyId: string, areaIds: ReadonlySet<string>, previous?: UserFormValues) {
  return userFormSchema.superRefine((values, ctx) => {
    const issue = (field: keyof UserFormValues, message: string) =>
      ctx.addIssue({ code: "custom", path: [field], message });

    if (values.primary_company_id && values.primary_company_id !== activeCompanyId) {
      issue("primary_company_id", "Pilih perusahaan aktif.");
    }
    if (values.primary_area_id && !areaIds.has(values.primary_area_id)) {
      issue("primary_area_id", "Pilih area milik perusahaan aktif.");
    }
    if (Boolean(values.primary_company_id) !== Boolean(values.primary_area_id)) {
      issue(values.primary_company_id ? "primary_area_id" : "primary_company_id", "Perusahaan dan area utama harus dipilih bersama.");
    }
    const placementChanged = !previous || values.primary_company_id !== previous.primary_company_id ||
      values.primary_area_id !== previous.primary_area_id || values.is_hris_user !== previous.is_hris_user;
    if (placementChanged && values.is_hris_user && !values.primary_company_id) {
      issue("primary_company_id", "Penempatan utama wajib untuk pengguna HRIS.");
    }
    if (!previous && !values.role_assignments.length) {
      issue("role_assignments", "Tambahkan minimal satu role.");
    }
    if (values.role_assignments.some((item) => item.company_id !== activeCompanyId)) {
      issue("role_assignments", "Penugasan harus memakai perusahaan aktif.");
    }
  });
}

export const passwordResetSchema = z.object({ password, confirmation: z.string() }).refine(
  ({ password, confirmation }) => password === confirmation,
  { path: ["confirmation"], message: "Konfirmasi kata sandi tidak cocok." },
);
export type PasswordResetValues = z.infer<typeof passwordResetSchema>;

const userRecordSchema = z.object({
  user_id: id,
  username: z.string(),
  full_name: z.string(),
  email: z.string().nullable(),
  status: userStatusSchema,
  is_hris_user: z.boolean(),
  primary_company_id: id.nullable(),
  primary_area_id: id.nullable(),
  created_at: z.iso.datetime({ offset: true }),
  role_assignments: z.array(assignment),
});
export type UserRecord = z.infer<typeof userRecordSchema>;
export const userPageSchema = z.object({
  items: z.array(userRecordSchema),
  page: z.number().int().positive(),
  page_size: z.number().int().positive(),
  total: z.number().int().nonnegative(),
});
export type UserPage = z.infer<typeof userPageSchema>;
export const areaAccessSchema = z.array(z.object({
  id, code: z.string(), name: z.string(), active: z.boolean(), assigned: z.boolean(), all_stores: z.boolean(),
}));
export const userOptionsSchema = z.object({
  actor_id: id.optional(),
  can_view_area_access: z.boolean().default(false),
  can_manage_area_access: z.boolean().default(false),
  areas: z.array(z.object({ id, name: z.string() })),
  roles: z.array(z.object({ role_id: id, company_id: id.nullable(), role_name: z.string(), role_code: z.string() })),
  can_create: z.boolean(),
  can_update: z.boolean(),
  can_export: z.boolean(),
});
export type UserOptions = z.infer<typeof userOptionsSchema>;

export function userError(error: unknown) {
  if (error instanceof ApiError) {
    if (error.status === 401) return "Sesi berakhir. Masuk kembali untuk melanjutkan.";
    if (error.status === 403) return "Akses ditolak untuk tindakan ini pada perusahaan aktif.";
    if (error.status === 404) return "Data atau layanan manajemen pengguna tidak tersedia.";
    if (error.status === 409) return "Username sudah digunakan.";
    if (error.status === 400 || error.status === 422) return "Periksa nilai form dan pilihan perusahaan, area, serta role.";
  }
  return "Layanan pengguna tidak dapat dihubungi. Silakan coba lagi.";
}
