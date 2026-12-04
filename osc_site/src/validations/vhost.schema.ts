import { z } from "zod";

const hostname = z.string().max(253).regex(/^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)*[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/);
const domain = hostname.refine(value => value.includes(".") && !z.ipv4().safeParse(value).success);
export const vhostInput = z.strictObject({
  domain_name: domain,
  forward_host: z.union([z.ipv4(), z.ipv6(), hostname]),
  forward_port: z.number().int().min(1).max(65535),
  ssl_forced: z.boolean(),
  hsts_enabled: z.boolean(),
});
const certificate = z.object({
  status: z.enum(["VALID", "PENDING", "EXPIRING", "EXPIRED", "REVOKED", "FAILED"]),
  valid_to: z.iso.datetime({ offset: true }).nullable(),
});
export const vhosts = z.array(z.object({
  ...vhostInput.shape,
  vhost_id: z.guid(),
  certificate: certificate.nullable(),
}));
export type VhostInput = z.infer<typeof vhostInput>;
export type Vhost = z.infer<typeof vhosts>[number];
