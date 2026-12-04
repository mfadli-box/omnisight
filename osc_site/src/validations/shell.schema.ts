import { z } from "zod";

const id = z.guid();
const label = z.string().trim().min(1).transform(s =>
  s.replace(/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/gi, "[referensi]"));
export const scopeSchema = z.object({ company_id: id, area_id: id.nullable() }).strict();
export type Scope = z.infer<typeof scopeSchema>;
export const profileSchema = z.object({
  full_name: label, email: label, role_name: label, is_mfa_active: z.boolean(),
  active_company_id: id, active_area_id: id.nullable(),
  permissions: z.array(z.object({
    sub_module_code: z.string(), can_read: z.boolean(), can_execute: z.boolean().default(false),
    can_create: z.boolean().default(false), can_update: z.boolean().default(false),
  })),
});
export const companiesSchema = z.array(z.object({ company_id: id, company_name: label }));
export const areasSchema = z.array(z.object({ area_id: id, area_name: label }));
export const editSchema = z.object({ full_name: z.string().trim().min(1).max(150) }).strict();
