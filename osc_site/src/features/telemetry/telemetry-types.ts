import { z } from "zod";

const counter = z.number().nonnegative();
const sampleSchema = z.object({
  received_at: z.iso.datetime({ offset: true }),
  metrics: z.object({
    cpu_percent: z.number().min(0).max(100),
    memory_total_bytes: counter,
    memory_used_bytes: counter,
    disk_total_bytes: counter,
    disk_used_bytes: counter,
    interfaces: z.array(z.object({
      name: z.string(),
      loopback: z.boolean(),
      bytes_sent: counter.nullable(),
      bytes_received: counter.nullable(),
    })),
  }),
});

export const telemetrySchema = z.object({
  agents: z.array(z.object({
    agent_id: z.string(),
    hostname: z.string().nullable(),
    status: z.enum(["ONLINE", "OFFLINE"]),
    active_endpoint: z.string().max(300).nullish(),
    endpoint_role: z.enum(["primary", "secondary"]).nullish(),
    credential_active: z.boolean().optional(),
    last_seen_at: z.iso.datetime({ offset: true }).nullable(),
  })),
  samples: z.array(sampleSchema).max(60),
});

export type TelemetryData = z.infer<typeof telemetrySchema>;
