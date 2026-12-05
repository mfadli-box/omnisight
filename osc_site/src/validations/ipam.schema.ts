import { z } from "zod";
import { displayText } from "./hardware.schema";

export const subnetSchema = z.object({ cidr_prefix: z.cidrv4().regex(/\.0\/24$/), gateway_ip: z.ipv4() });
export const subnetOptions = z.array(z.object({ id: z.guid(), label: subnetSchema.shape.cidr_prefix }));
export const allocationsSchema = z.array(z.object({
  ip_address: z.ipv4(), mac_address: z.mac().nullable(),
  status: z.enum(["FREE", "ALLOCATED", "RESERVED", "CONFLICT", "DHCP_DYNAMIC", "STALE"]),
  device_hostname: displayText.nullable(), store_id: z.guid().nullable(), server_id: z.guid().nullable(),
})).max(256);
export type Allocation = z.infer<typeof allocationsSchema>[number];
export const claimSchema = z.strictObject({
  ip_address: z.ipv4(), status: z.enum(["ALLOCATED", "RESERVED"]), mac_address: z.mac().optional(),
});
