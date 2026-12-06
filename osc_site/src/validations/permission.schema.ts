import { z } from "zod";
import { displayText } from "./hardware.schema";

export const actionsSchema = z.strictObject({
  can_create: z.boolean(), can_read: z.boolean(), can_update: z.boolean(), can_delete: z.boolean(), can_execute: z.boolean(),
});
export const permissionMatrixSchema = z.array(z.object({
  id: z.guid(), name: displayText, editable: z.boolean(),
  modules: z.array(z.object({ ...actionsSchema.shape, code: z.string(), label: displayText })),
}));
