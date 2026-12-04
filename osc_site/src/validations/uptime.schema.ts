import { z } from "zod";

const bucket = z.object({
  checks: z.int().nonnegative(),
  successful: z.int().nonnegative(),
  avg_latency_ms: z.number().nonnegative().nullable(),
}).refine(value => value.successful <= value.checks && (value.checks > 0 || value.avg_latency_ms === null));

export const uptimeSchema = z.array(z.object({
  target_id: z.guid(),
  target_name: z.string().trim().min(1),
  target_type: z.enum(["HTTP", "HTTPS", "TCP", "ICMP_PING"]),
  is_up: z.boolean().nullable(),
  http_status_code: z.int().min(100).max(599).nullable(),
  ssl_days_remaining: z.int().nullable(),
  last_check_at: z.iso.datetime({ offset: true }).nullable(),
  last_24h: z.array(bucket).length(24),
  last_30d: z.array(bucket).length(30),
}));

export type UptimeTarget = z.infer<typeof uptimeSchema>[number];
