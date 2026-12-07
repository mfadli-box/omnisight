import { NextRequest, NextResponse } from "next/server";
import { companies } from "@/lib/companies";
import { authFetch, authenticatedSession, error, publicAuth, sameOrigin } from "@/lib/bff";
import { tokenExpiry, writeSession } from "@/lib/session";

export async function POST(request: NextRequest) {
  if (!sameOrigin(request)) return error("forbidden", 403);
  try {
    const body = await request.json();
    const companyId = body.companyId ?? body.company_id;
    if (typeof companyId !== "string" || !companies().some((company) => company.id === companyId)) return error("invalid_company", 403);
    const response = await authFetch("login", companyId, { username: body.username, password: body.password, recovery_password: body.recoveryPassword ?? body.recovery_password ?? "" });
    if (!response.ok) return error("authentication_failed", response.status);
    const data = await response.json();
    if (data.status === "authenticated") {
      const session = authenticatedSession(data, companyId);
      if (!session) return error("invalid_response", 502);
      await writeSession(session);
    } else if (data.status === "mfa_required" && typeof data.challenge_token === "string") {
      const expiresAt = tokenExpiry(data.challenge_token);
      if (expiresAt <= Date.now() / 1000) return error("invalid_response", 502);
      await writeSession({ companyId, challengeToken: data.challenge_token, expiresAt });
    } else if (data.status !== "recovery_required") return error("invalid_response", 502);
    return NextResponse.json(publicAuth(data), { headers: { "Cache-Control": "no-store" } });
  } catch { return error("service_unavailable", 503); }
}
