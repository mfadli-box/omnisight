import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";
import { allocationsSchema, claimSchema, subnetSchema } from "@/validations/ipam.schema";
import { scopeSchema } from "@/validations/shell.schema";

function reply(status: number, body: unknown = {}) {
  return NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
}

async function handle(request: NextRequest, context: { params: Promise<{ parts?: string[] }> }) {
  const { parts = [] } = await context.params;
  const [id, ip] = parts;
  const method = request.method;
  const list = method === "GET" && parts.length === 0;
  if (!list && (!z.guid().safeParse(id).success ||
      (method === "PATCH" ? parts.length !== 2 || !z.ipv4().safeParse(ip).success : parts.length !== 1))) return reply(404);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply(401);
  const scope = scopeSchema.safeParse({ company_id: request.headers.get("X-Company-ID"), area_id: request.headers.get("X-Area-ID") });
  if (!scope.success || !scope.data.area_id) return reply(400);
  const query = new URLSearchParams({ company_id: scope.data.company_id, area_id: scope.data.area_id });
  const headers = new Headers({ Authorization: "Bearer " + token });
  async function upstream(path: string, init?: RequestInit) {
    const url = new URL("/api/v1/np/ipam/subnets/" + path, process.env.INTERNAL_API_URL);
    url.search = query.toString();
    return fetch(url, { headers, redirect: "error", cache: "no-store", signal: AbortSignal.timeout(10000), ...init });
  }

  try {
    if (list) {
      const ids = z.array(z.guid()).parse((process.env.IPAM_SUBNET_IDS || "").split(",").map(s => s.trim()).filter(Boolean));
      const options = [];
      for (const candidate of new Set(ids)) {
        const res = await upstream(candidate + "/available");
        if (res.status === 404) continue;
        if (!res.ok) return reply(res.status);
        const data = await res.json();
        if (z.cidrv4().safeParse(data.cidr_prefix).success && data.cidr_prefix.endsWith("/24")) {
          options.push({ id: candidate, label: subnetSchema.parse(data).cidr_prefix });
        }
      }
      return reply(200, options);
    }
    if (method === "GET") {
      const [meta, rows] = await Promise.all([upstream(id + "/available"), upstream(id + "/allocations")]);
      if (!meta.ok || !rows.ok) return reply(!meta.ok ? meta.status : rows.status);
      const subnet = subnetSchema.parse(await meta.json());
      const allocations = allocationsSchema.parse(await rows.json());
      const prefix = subnet.cidr_prefix.slice(0, -4);
      if (allocations.some(row => !row.ip_address.startsWith(prefix))) return reply(502);
      return reply(200, { ...subnet, allocations });
    }
    if (!trustedOrigin(request)) return reply(403);
    if (!request.headers.get("content-type")?.startsWith("application/json")) return reply(415);
    const schema = method === "POST" ? claimSchema : z.strictObject({ status: z.literal("FREE") });
    const body = schema.safeParse(await request.json().catch(() => null));
    if (!body.success) return reply(400);
    headers.set("Content-Type", "application/json");
    const res = await upstream(id + "/allocations" + (ip ? "/" + ip : ""), { method, body: JSON.stringify(body.data) });
    return reply(res.ok ? 200 : res.status);
  } catch {
    return reply(502);
  }
}

export { handle as GET, handle as POST, handle as PATCH };
