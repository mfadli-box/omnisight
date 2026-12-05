import { z } from "zod";

export const locationSchema = z.object({
  latitude: z.number().min(-90).max(90),
  longitude: z.number().min(-180).max(180),
  name: z.string(),
});

export const threatsSchema = z.array(z.object({
  event_type: z.string(), severity: z.string(), source_ip: z.union([z.ipv4(), z.ipv6()]),
  route: z.string().nullable(), action: z.string(), timestamp: z.iso.datetime({ offset: true }),
  location: locationSchema.nullish(),
}));
export type Threat = z.infer<typeof threatsSchema>[number];

export const wafRuleId = z.enum(["SQLI_ATTEMPT", "XXE_ATTEMPT", "XSS_ATTEMPT", "PATH_TRAVERSAL"]);
export const wafRulesSchema = z.array(z.object({ id: wafRuleId, enabled: z.boolean() }));
export type WafRule = z.infer<typeof wafRulesSchema>[number];
