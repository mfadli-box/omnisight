import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";
import { moveSchema, rackList, rackMap } from "@/validations/dcim.schema";

function reply(status: number, data: unknown = {}) {
  return NextResponse.json(data, { status, headers: { "Cache-Control": "private, no-store" } });
}

async function handle(request: NextRequest, context: { params: Promise<{ path?: string[] }> }) {
  const { path = [] } = await context.params;
  const write = request.method === "PUT";
  const guid = z.guid();
  if (write ? path.length !== 3 || path[1] !== "placements" || !guid.safeParse(path[2]).success :
    path.length > 1) return reply(404);
  if (path.length && !guid.safeParse(path[0]).success) return reply(404);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply(401);
  const company = guid.safeParse(request.headers.get("X-Company-ID"));
  if (!company.success) return reply(400);
  const headers = new Headers({ Authorization: "Bearer " + token });
  let body: string | undefined;
  if (write) {
    if (!trustedOrigin(request)) return reply(403);
    if (!request.headers.get("content-type")?.startsWith("application/json")) return reply(415);
    const move = moveSchema.safeParse(await request.json().catch(() => null));
    if (!move.success) return reply(400);
    headers.set("Content-Type", "application/json");
    body = JSON.stringify(move.data);
  }
  try {
    const url = new URL(["/api/v1/am/racks", ...path].join("/"), process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", company.data);
    const result = await fetch(url, { method: request.method, headers, body,
      redirect: "error", cache: "no-store", signal: AbortSignal.timeout(10000) });
    if (!result.ok) return reply(result.status >= 500 ? 503 : result.status);
    if (write) return new NextResponse(null, { status: 204 });
    const parsed = (path.length ? rackMap : rackList).safeParse(await result.json());
    return parsed.success ? reply(200, parsed.data) : reply(502);
  } catch {
    return reply(503);
  }
}
export { handle as GET, handle as PUT };
