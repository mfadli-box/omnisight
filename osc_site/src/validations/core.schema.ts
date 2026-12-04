import { z } from "zod";
import { uptimeSchema } from "./uptime.schema";

export const pamInput = z.object({
  title: z.string().trim().min(1).max(100),
  protocol: z.enum(["SSH", "RDP"]),
  host: z.string().trim().pipe(z.union([z.ipv4(), z.ipv6()])),
  port: z.number().int().min(1).max(65535),
  username: z.string().trim().min(1).max(50),
  password: z.string().min(1).max(1024).optional(),
  private_key: z.string().min(1).max(16384).optional(),
}).strict().refine(value => Boolean(value.password || (value.protocol === "SSH" && value.private_key)));

export const agentMetricsSchema = z.array(z.object({
  server_id: z.guid(), sample_at: z.iso.datetime({ offset: true }).nullable(),
  host: z.string(), online: z.boolean().nullable(), cpu: z.number().nullable(),
  ram: z.number().nullable(), disk: z.number().nullable(),
  status: z.enum(["ONLINE", "OFFLINE", "DEGRADED"]).nullish(),
  disk_read_bytes_per_second: z.number().nonnegative().nullish(),
  disk_write_bytes_per_second: z.number().nonnegative().nullish(),
  network_rx_bytes_per_second: z.number().nonnegative().nullish(),
  network_tx_bytes_per_second: z.number().nonnegative().nullish(),
}));
export type AgentMetric = z.infer<typeof agentMetricsSchema>[number];

export const coreResources = {
  uptime: { path: "/api/v1/mn/uptime", schema: uptimeSchema },
  pam: { path: "/api/v1/se/pam/credentials", schema: z.array(z.object({
    title: z.string(), protocol: z.string(), host: z.string(), port: z.number(),
    username: z.string(), has_password: z.boolean(), has_private_key: z.boolean(),
  })) },
  threats: { path: "/api/v1/se/threats", schema: z.array(z.object({
    event_type: z.string(), severity: z.string(), source_ip: z.string(),
    route: z.string().nullable(), action: z.string(), timestamp: z.string(),
  })) },
  agents: { path: "/api/v1/mn/agent-metrics", schema: agentMetricsSchema },
};
export type Resource = keyof typeof coreResources;
