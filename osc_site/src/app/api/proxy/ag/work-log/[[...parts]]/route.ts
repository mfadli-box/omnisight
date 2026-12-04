import { NextRequest, NextResponse } from "next/server";
import { queueResponse, reportResponse, workLogId } from "@/validations/work-log.schema";

export const dynamic = "force-dynamic";

function reply(body: unknown, status = 200) {
  return NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
}

async function handle(request: NextRequest, { params }: { params: Promise<{ parts?: string[] }> }) {
  const parts = (await params).parts ?? [];
  const list = request.method === "GET" && parts.length === 0;
  const detail = request.method === "GET" && parts.length === 1 && workLogId.safeParse(parts[0]).success;
  const force = request.method === "POST" && parts.length === 3 && parts[0] === "queue"
    && workLogId.safeParse(parts[1]).success && parts[2] === "force-sync";
  if (!list && !detail && !force) return reply({}, 404);
  if (force && request.headers.get("origin") !== (process.env.APP_ORIGIN || request.nextUrl.origin))
    return reply({}, 403);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply({}, 401);
  const company = request.headers.get("X-Company-ID");
  if (company !== null && !workLogId.safeParse(company).success) return reply({}, 400);
  const headers = new Headers({ Authorization: "Bearer " + token });
  const area = request.headers.get("X-Area-ID");
  if (area) {
    if (!workLogId.safeParse(area).success) return reply({}, 400);
    headers.set("X-Area-ID", area);
  }
  try {
    const url = new URL(["/api/v1/ag/work-log", ...parts].join("/"), process.env.INTERNAL_API_URL);
    if (company) url.searchParams.set("company_id", company);
    if (area) url.searchParams.set("area_id", area);
    if (list) {
      const page = request.nextUrl.searchParams.get("page") ?? "0";
      if (!/^\d{1,9}$/.test(page)) return reply({}, 400);
      url.searchParams.set("page", page);
    }
    const response = await fetch(url, { method: request.method, headers, cache: "no-store",
      redirect: "error", signal: AbortSignal.timeout(15000) });
    if (!response.ok) return reply({}, [401, 403, 404, 409].includes(response.status) ? response.status : 503);
    if (force) return reply({}, response.status === 202 ? 202 : 502);
    const schema = list ? queueResponse : reportResponse;
    const result = schema.safeParse(await response.json());
    return result.success ? reply(result.data) : reply({}, 502);
  } catch {
    return reply({}, 503);
  }
}

export { handle as GET, handle as POST };
