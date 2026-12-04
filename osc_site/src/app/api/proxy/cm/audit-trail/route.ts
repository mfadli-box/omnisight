import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { auditResponse } from "@/validations/audit.schema";

export const dynamic = "force-dynamic";

function reply(body: unknown, status = 200) {
  return NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
}

export async function GET(request: NextRequest) {
  const session = request.cookies.get("omnisight_session")?.value;
  if (!session) return reply({}, 401);
  try {
    const url = new URL("/api/v1/cm/audit-trail", process.env.INTERNAL_API_URL);
    url.searchParams.set("actions", "CREATE,UPDATE,DELETE");
    const headers = new Headers({ Authorization: `Bearer ${session}` });
    for (const name of ["X-Company-ID", "X-Area-ID"]) {
      const value = request.headers.get(name);
      if (value && !z.guid().safeParse(value).success) return reply({}, 400);
      if (value) if (name === "X-Company-ID" && value) url.searchParams.set("company_id", value);
    }
    const response = await fetch(url, {
      headers,
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(20000),
    });
    if (!response.ok) return reply({}, [401, 403].includes(response.status) ? response.status : 503);
    const parsed = auditResponse.safeParse(await response.json());
    return parsed.success ? reply(parsed.data) : reply({}, 502);
  } catch {
    return reply({}, 503);
  }
}
