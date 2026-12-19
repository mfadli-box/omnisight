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
    server_id: z.uuid().nullish(),
    hostname: z.string().nullable(),
    status: z.enum(["ONLINE", "OFFLINE"]),
    active_endpoint: z.string().max(300).nullish(),
    endpoint_role: z.enum(["primary", "secondary"]).nullish(),
    uninstalled: z.boolean().optional(),
    credential_active: z.boolean().optional(),
    agent_info: z.object({
      version: z.string().max(32),
      mode: z.enum(["windows_service", "systemd", "container", "process"]),
      primary: z.string().max(300),
      secondary: z.string().max(300).nullish(),
    }).nullish(),
    delivery_age_seconds: z.number().int().nonnegative().nullish(),
    clock_offset_seconds: z.number().int().nullish(),
    queue_depth: z.number().int().min(0).max(86400).nullish(),
    last_sync_at: z.iso.datetime({ offset: true }).nullish(),
    last_seen_at: z.iso.datetime({ offset: true }).nullable(),
  })),
  samples: z.array(sampleSchema).max(60),
});

export type TelemetryData = z.infer<typeof telemetrySchema>;

export type AgentPermissions = { can_create: boolean; can_delete: boolean; can_update: boolean; can_export: boolean };
