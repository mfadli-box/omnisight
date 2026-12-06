import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";
import { actionsSchema, permissionMatrixSchema } from "@/validations/permission.schema";
import { scopeSchema } from "@/validations/shell.schema";

async function handle(request: NextRequest, context: { params: Promise<{ parts?: string[] }> }) {
  const token = request.cookies.get("omnisight_session")?.value;
  const reply = (status: number, data: unknown = {}) => NextResponse.json(data, {
    status, headers: { "Cache-Control": "private, no-store" },
  });
  if (!token) return reply(401);
  const scope = scopeSchema.safeParse({ company_id: request.headers.get("X-Company-ID"), area_id: request.headers.get("X-Area-ID") });
  if (!scope.success) return reply(400);
  const { parts = [] } = await context.params;
  const write = request.method === "PUT";
  let body: string | undefined;
  let path = "/baas/v1/tenant/permission-matrix";
  if (write) {
    if (!trustedOrigin(request)) return reply(403);
    if (parts.length !== 2 || !z.guid().safeParse(parts[0]).success || !/^[A-Z]{2}\d{2}$/.test(parts[1])) return reply(404);
    if (!request.headers.get("content-type")?.startsWith("application/json")) return reply(415);
    const parsed = actionsSchema.safeParse(await request.json().catch(() => null));
    if (!parsed.success) return reply(400);
    path += "/" + parts.join("/");
    body = JSON.stringify(parsed.data);
  } else if (parts.length) return reply(404);
  try {
    const upstream = new URL(path, process.env.INTERNAL_API_URL);
    upstream.searchParams.set("company_id", scope.data.company_id);
    if (scope.data.area_id) upstream.searchParams.set("area_id", scope.data.area_id);
    const response = await fetch(upstream, { method: request.method, body, redirect: "error", cache: "no-store",
      signal: AbortSignal.timeout(10000), headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" } });
    if (!response.ok) return reply(response.status);
    return write ? reply(200) : reply(200, permissionMatrixSchema.parse(await response.json()));
  } catch {
    return reply(503);
  }
}

export { handle as GET, handle as PUT };
