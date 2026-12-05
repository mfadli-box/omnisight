import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";
import { accountSchema, inventorySchema, storesSchema } from "@/validations/hardware.schema";
import { scopeSchema } from "@/validations/shell.schema";

function reply(status: number, body: unknown = {}) {
  return NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
}

async function handle(request: NextRequest, context: { params: Promise<{ path?: string[] }> }) {
  const { path = [] } = await context.params;
  const write = request.method === "POST";
  const list = path.length === 0 && !write;
  if (!list && (path.length !== 2 || !z.guid().safeParse(path[0]).success ||
    path[1] !== (write ? "accounts" : "hardware"))) return reply(404);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply(401);
  if (write && !trustedOrigin(request)) return reply(403);
  const scope = scopeSchema.safeParse({
    company_id: request.headers.get("X-Company-ID"), area_id: request.headers.get("X-Area-ID"),
  });
  if (!scope.success || !scope.data.area_id) return reply(400);
  const headers = new Headers({ Authorization: "Bearer " + token });
  let body: string | undefined;
  if (write) {
    if (!request.headers.get("content-type")?.startsWith("application/json")) return reply(415);
    const account = accountSchema.safeParse(await request.json().catch(() => null));
    if (!account.success) return reply(400);
    body = JSON.stringify(account.data);
    headers.set("Content-Type", "application/json");
  }
  try {
    const url = new URL(["/api/v1/am/stores", ...path].join("/"), process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", scope.data.company_id);
    url.searchParams.set("area_id", scope.data.area_id);
    const response = await fetch(url, { method: request.method, headers, body,
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000) });
    if (!response.ok) return reply(response.status >= 500 ? 503 : response.status);
    if (write) return reply(201);
    const parsed = (list ? storesSchema : inventorySchema).safeParse(await response.json());
    return parsed.success ? reply(200, parsed.data) : reply(502);
  } catch {
    return reply(503);
  }
}

export { handle as GET, handle as POST };
