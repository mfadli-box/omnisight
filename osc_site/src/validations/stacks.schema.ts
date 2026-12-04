import { z } from "zod";

export const stackName = z.string().regex(/^[a-z][a-z0-9-]{0,62}$/);
export const stackAction = z.enum(["deploy", "start", "restart", "stop"]);
export type StackAction = z.infer<typeof stackAction>;
export const deploySchema = z.object({ compose_yaml: z.string().min(1).refine(value => value.trim().length > 0) }).strict();
export const stackStatus = z.object({
  services: z.array(z.object({
    service: z.string().nullable().transform(value => value?.replace(/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/gi, "[referensi]") || "Layanan"),
    state: z.string().nullable(),
    status: z.string().nullable(),
    cpu_percent: z.number().nonnegative().nullable(),
    memory_bytes: z.number().nonnegative().nullable(),
    memory_limit_bytes: z.number().nonnegative().nullable(),
  })),
});
export type StackService = z.infer<typeof stackStatus>["services"][number];
