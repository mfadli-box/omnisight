import { z } from "zod";

export const workLogId = z.string().uuid();
const displayText = z.string().transform(value =>
  value.replace(/[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}/gi, "[referensi]"));

const row = z.object({
  queue_id: workLogId.nullable(),
  log_id: workLogId,
  task_title: displayText,
  doc_path: displayText,
  sync_status: z.enum(["PENDING", "IN_PROGRESS", "SYNCED", "FAILED"]).nullable(),
  retry_count: z.number().int().nonnegative(),
  next_retry_at: z.string().datetime({ offset: true }).nullable(),
});
export const queueResponse = z.object({ data: z.array(row), has_more: z.boolean(), can_execute: z.boolean() });
export const reportResponse = z.object({ data: z.object({ markdown: displayText }) });
export type QueueRow = z.infer<typeof row>;
