import { z } from "zod";
export const loginSchema = z.object({ companyId: z.string().uuid(), username: z.string().trim().min(1).max(256), password: z.string().min(1).max(1024), recoveryPassword: z.string().max(1024) });
