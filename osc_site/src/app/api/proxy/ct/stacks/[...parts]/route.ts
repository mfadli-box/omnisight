import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";
import { deployBodyLimit, deploySchema, stackAction, stackName, stackStatus } from "@/validations/stacks.schema";

export const dynamic = "force-dynamic";
const headers = { "Cache-Control": "private, no-store" };
const empty = (status: number) => new NextResponse(null, { status, headers });

async function handle(request: NextRequest, { params }: { params: Promise<{ parts: string[] }> }) {
  const { parts } = await params;
  const [name, action] = parts;
  const write = request.method === "POST";
  if (!stackName.safeParse(name).success || parts.length !== (write ? 2 : 1)
      || (write && !stackAction.safeParse(action).success)) return empty(404);
  if (write && !trustedOrigin(request)) return empty(403);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return empty(401);
  const company = z.guid().nullable().safeParse(request.headers.get("X-Company-ID"));
  if (!company.success) return empty(400);

  let body: string | undefined;
  if (action === "deploy") {
    if (!request.headers.get("content-type")?.startsWith("application/json")) return empty(415);
    const length = Number(request.headers.get("content-length") ?? NaN);
    if (!Number.isSafeInteger(length) || length < 0) return empty(411);
    if (length > deployBodyLimit) return empty(413);
    const payload = deploySchema.safeParse(await request.json().catch(() => null));
    if (!payload.success || payload.data.stack_name !== name) return empty(400);
    body = JSON.stringify(payload.data);
  }
  try {
    const url = new URL(["/api/v1/ct/stacks", ...parts].join("/"), process.env.INTERNAL_API_URL);
    if (company.data) url.searchParams.set("company_id", company.data);
    const upstream = await fetch(url, {
      method: request.method, body, headers: { Authorization: "Bearer " + token, "Content-Type": "application/json" },
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(60000),
    });
    if (!upstream.ok) return empty([400, 401, 403, 404, 409, 412, 413, 503].includes(upstream.status) ? upstream.status : 502);
    if (write) return empty(upstream.status === 204 ? 204 : 502);
    const result = stackStatus.safeParse(await upstream.json());
    return result.success ? NextResponse.json(result.data, { headers }) : empty(502);
  } catch {
    return empty(503);
  }
}

export { handle as GET, handle as POST };
