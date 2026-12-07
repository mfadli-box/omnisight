import "server-only";

import { NextRequest, NextResponse } from "next/server";
import { baseUrl, error, refreshSession } from "@/lib/bff";
import { clearSession, readSession, tokenExpiry, writeSession } from "@/lib/session";
import { telemetrySchema } from "@/components/telemetry/telemetry-types";

export async function telemetryProxy(request: NextRequest) {
  const agentIds = request.nextUrl.searchParams.getAll("agent_id");
  if (agentIds.length > 1 || agentIds.some((id) => !/^[a-zA-Z0-9_-]{1,128}$/.test(id))) {
    return error("invalid_agent_id", 400);
  }
  try {
    let session = await readSession();
    if (!session?.accessToken || !session.refreshToken) return error("authentication_failed", 401);
    const company = request.headers.get("x-company-id");
    if (company !== null && company !== session.companyId) return error("company_access_denied", 403);

    if (tokenExpiry(session.accessToken) <= Date.now() / 1000 + 60) {
      const result = await refreshSession(session);
      if (!result.session) {
        if (result.status === 401 || result.status === 403) await clearSession();
        return error("authentication_failed", result.status);
      }
      session = result.session;
      await writeSession(session);
    }

    const url = new URL(`${baseUrl()}/api/v1/telemetry/metrics`);
    if (agentIds.length) url.searchParams.set("agent_id", agentIds[0]);
    const upstream = await fetch(url, {
      headers: { Authorization: `Bearer ${session.accessToken}`, "X-Company-ID": session.companyId },
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.any([request.signal, AbortSignal.timeout(8000)]),
    });
    if (!upstream.ok) return error("telemetry_query_failed", upstream.status);
    const parsed = telemetrySchema.safeParse(await upstream.json().catch(() => null));
    if (!parsed.success) return error("invalid_telemetry_response", 502);
    return NextResponse.json(parsed.data, { headers: { "Cache-Control": "no-store" } });
  } catch {
    return error("telemetry_unavailable", 503);
  }
}
