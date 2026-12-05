import { NextRequest, NextResponse } from "next/server";
import { trustedOrigin } from "@/services/origin";
import { wafRuleId, wafRulesSchema } from "@/validations/threats.schema";

function reply(status: number, data: unknown = {}) {
  return NextResponse.json(data, { status, headers: { "Cache-Control": "private, no-store" } });
}

async function handle(request: NextRequest) {
  const session = request.cookies.get("omnisight_session")?.value;
  if (!session) return reply(401);
  const headers = new Headers({ Authorization: "Bearer " + session });
  let path = "/api/v1/se/waf/rules";
  let body: string | undefined;
  if (request.method === "PUT") {
    if (!trustedOrigin(request)) return reply(403);
    const rule = wafRuleId.safeParse(request.nextUrl.searchParams.get("id"));
    const enabled = request.nextUrl.searchParams.get("enabled");
    if (!rule.success || (enabled !== "true" && enabled !== "false")) return reply(400);
    path += "/" + rule.data;
    body = JSON.stringify({ enabled: enabled === "true" });
    headers.set("Content-Type", "application/json");
  }
  try {
    const response = await fetch(new URL(path, process.env.INTERNAL_API_URL), {
      method: request.method, headers, body, redirect: "error", cache: "no-store",
      signal: AbortSignal.timeout(10000),
    });
    if (!response.ok) return reply(response.status >= 500 ? 503 : response.status);
    if (request.method === "PUT") return reply(200);
    const rules = wafRulesSchema.safeParse(await response.json());
    return rules.success ? reply(200, rules.data) : reply(502);
  } catch {
    return reply(503);
  }
}

export { handle as GET, handle as PUT };
