import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";
import { vhostInput, vhosts } from "@/validations/vhost.schema";

const headers = { "Cache-Control": "private, no-store" };
const empty = (status: number) => new NextResponse(null, { status, headers });

async function handle(request: NextRequest, { params }: { params: Promise<{ parts?: string[] }> }) {
  const { parts = [] } = await params;
  const method = request.method;
  const list = method === "GET" && parts.length === 0;
  const create = method === "POST" && parts.length === 0;
  const hasId = z.guid().safeParse(parts[0]).success;
  const edit = method === "PATCH" && hasId && parts.length === 1;
  const renew = method === "POST" && hasId && parts.length === 2 && parts[1] === "renew";
  if (!(list || create || edit || renew)) return empty(404);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return empty(401);
  if (!list && !trustedOrigin(request)) return empty(403);
  const company = z.guid().safeParse(request.headers.get("X-Company-ID"));
  if (!company.success) return empty(400);

  let body: string | undefined;
  if (create || edit) {
    if (!request.headers.get("content-type")?.startsWith("application/json")) return empty(415);
    const length = Number(request.headers.get("content-length") ?? NaN);
    if (!Number.isSafeInteger(length) || length < 0) return empty(411);
    if (length > 4096) return empty(413);
    const parsed = vhostInput.safeParse(await request.json().catch(() => null));
    if (!parsed.success) return empty(400);
    body = JSON.stringify(parsed.data);
  }
  try {
    const url = new URL(["/api/v1/np/vhosts", ...parts].join("/"), process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", company.data);
    const response = await fetch(url, {
      method, body, cache: "no-store", redirect: "error", signal: AbortSignal.timeout(15000),
      headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
    });
    if (!response.ok) return empty(response.status);
    if (!list) return empty(response.status);
    const data = vhosts.safeParse(await response.json());
    return data.success ? NextResponse.json(data.data, { headers }) : empty(502);
  } catch {
    return empty(503);
  }
}

export { handle as GET, handle as PATCH, handle as POST };
