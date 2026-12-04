import { z } from "zod";

const label = z.string().trim().min(1).transform(value =>
  value.replace(/[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}/gi, "[referensi]"));
const bytes = z.number().int().nonnegative().safe();
export const inventorySchema = z.object({
  hosts: z.array(z.object({
    host_id: z.string().uuid(),
    host_name: label,
    containers: z.array(z.object({ container_id: z.string().regex(/^[a-f0-9]{64}$/), name: label })),
    images: z.array(z.object({ repository: label, tag: label, size_bytes: bytes, is_dangling: z.boolean() })),
  })),
});
export const pruneRequest = z.object({ host_id: z.string().uuid() }).strict();
export const pruneResult = z.object({ reclaimed_bytes: bytes });
export type Host = z.infer<typeof inventorySchema>["hosts"][number];
