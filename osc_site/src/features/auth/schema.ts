import { z } from "zod";

export const companyCodePattern = /^[a-z0-9._-]{1,64}$/i;

export const loginSchema = z.object({
  company: z.string().refine((value) => (value.startsWith("code:") && companyCodePattern.test(value.slice(5)))
    || (value.startsWith("id:") && z.guid().safeParse(value.slice(3)).success), "Pilih perusahaan."),
  username: z.string().trim().min(1, "Masukkan nama pengguna.").max(256),
  password: z.string().min(1, "Masukkan kata sandi.").max(1024),
});

export const mfaSchema = z.object({
  code: z.string().regex(/^\d{6}$/, "Masukkan kode autentikasi 6 digit."),
});

export type LoginValues = z.infer<typeof loginSchema>;
export type MfaValues = z.infer<typeof mfaSchema>;
