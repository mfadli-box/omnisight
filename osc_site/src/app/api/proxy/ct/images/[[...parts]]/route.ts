import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { inventorySchema, pruneRequest, pruneResult } from "@/validations/container-images.schema";

export const dynamic = "force-dynamic";
const headers = { "Cache-Control": "private, no-store" };
const empty = (status: number) => new NextResponse(null, { status, headers });

async function handle(request: NextRequest, { params }: { params: Promise<{ parts?: string[] }> }) {
  const write = request.method === "POST";
  if (((await params).parts ?? []).join("/") !== (write ? "prune" : "")) return empty(404);
  if (write && request.headers.get("origin") !== (process.env.APP_ORIGIN || request.nextUrl.origin)) return empty(403);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return empty(401);
  const company = z.guid().safeParse(request.headers.get("X-Company-ID"));
  if (!company.success) return empty(400);
  let body: string | undefined;
  if (write) {
    if (!request.headers.get("content-type")?.startsWith("application/json")) return empty(415);
    const length = Number(request.headers.get("content-length") ?? NaN);
    if (!Number.isSafeInteger(length) || length < 0) return empty(411);
    if (length > 256) return empty(413);
    const parsed = pruneRequest.safeParse(await request.json().catch(() => null));
    if (!parsed.success) return empty(400);
    body = JSON.stringify(parsed.data);
  }
  try {
    const url = new URL(write ? "/api/v1/ct/images/prune" : "/api/v1/ct/images", process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", company.data);
    const upstream = await fetch(url, { method: request.method, body, cache: "no-store", redirect: "error",
      signal: AbortSignal.timeout(60000), headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" } });
    if (!upstream.ok) return empty([400, 401, 403, 404, 409, 503].includes(upstream.status) ? upstream.status : 502);
    const parsed = (write ? pruneResult : inventorySchema).safeParse(await upstream.json());
    return parsed.success ? NextResponse.json(parsed.data, { headers }) : empty(502);
  } catch {
    return empty(503);
  }
}
export { handle as GET, handle as POST };
