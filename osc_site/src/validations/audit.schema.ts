import { z } from "zod";

export const auditActions = ["CREATE", "UPDATE", "DELETE"] as const;
const snapshot = z.record(z.string(), z.unknown()).nullable();
export const auditResponse = z.object({
  data: z.array(z.object({
    id: z.guid(),
    created_at: z.string().datetime({ offset: true }),
    user_name: z.string().nullish(),
    menu_code: z.string().nullish(),
    resource_name: z.string(),
    action: z.enum(auditActions),
    old_values: snapshot,
    new_values: snapshot,
  })),
});
export type AuditRow = z.infer<typeof auditResponse>["data"][number];
