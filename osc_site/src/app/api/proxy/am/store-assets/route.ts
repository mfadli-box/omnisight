import { NextRequest, NextResponse } from "next/server";
import { scopeSchema } from "@/validations/shell.schema";
import { storeAssetsSchema } from "@/validations/store-assets.schema";

function reply(status: number, body: unknown = {}) {
  return NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
}

export async function GET(request: NextRequest) {
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply(401);
  const scope = scopeSchema.safeParse({
    company_id: request.headers.get("X-Company-ID"), area_id: request.headers.get("X-Area-ID"),
  });
  if (!scope.success || !scope.data.area_id) return reply(400);

  try {
    const url = new URL("/api/v1/am/store-assets", process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", scope.data.company_id);
    url.searchParams.set("area_id", scope.data.area_id);
    const response = await fetch(url, { headers: { Authorization: "Bearer " + token },
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000) });
    if (!response.ok) return reply(response.status >= 500 ? 503 : response.status);
    const result = storeAssetsSchema.safeParse(await response.json());
    return result.success ? reply(200, result.data) : reply(502);
  } catch {
    return reply(503);
  }
}
