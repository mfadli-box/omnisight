import { z } from "zod";
import { displayText } from "./hardware.schema";

export const stackName = z.string().regex(/^[a-z][a-z0-9-]{0,62}$/);
export const stackAction = z.enum(["deploy", "start", "restart", "stop"]);
export type StackAction = z.infer<typeof stackAction>;
export const deploySchema = z.strictObject({
  host_id: z.guid(),
  stack_name: stackName,
  compose_content: z.string().refine(value => value.trim().length > 0),
});
export type StackDeployment = z.infer<typeof deploySchema>;
export const deployBodyLimit = 128 * 1024;
export const dockerHosts = z.array(z.object({
  host_id: z.guid(),
  host_name: displayText,
  host_ip: z.union([z.ipv4(), z.ipv6()]).nullable(),
  status: z.enum(["ONLINE", "OFFLINE"]),
  can_deploy: z.boolean(),
}));
export type DockerHost = z.infer<typeof dockerHosts>[number];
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
