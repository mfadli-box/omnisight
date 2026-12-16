import { NextRequest, NextResponse } from "next/server";
import { authFetch, authenticatedSession, baseUrl, error, publicAuth, sameOrigin } from "@/lib/bff";
import { tokenExpiry, writeSession } from "@/lib/session";

export async function POST(request: NextRequest) {
  if (!sameOrigin(request)) return error("forbidden", 403);
  try {
    const body = await request.json();
    let companyId = body.companyId ?? body.company_id;
    const code = typeof body.companyCode === "string" ? body.companyCode.trim() : "";
    if (!companyId && /^[a-z0-9._-]{1,64}$/i.test(code)) {
      const lookup = await fetch(baseUrl() + "/api/v1/auth/companies/" + encodeURIComponent(code), {
        cache: "no-store", redirect: "error", signal: AbortSignal.timeout(5000),
      });
      if (!lookup.ok) return error("authentication_failed", lookup.status === 401 ? 401 : 503);
      companyId = (await lookup.json()).id;
    }
    if (typeof companyId !== "string" || !/^[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(companyId)) {
      return error("invalid_company", 400);
    }
    const response = await authFetch("login", companyId, { username: body.username, password: body.password });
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
    } else return error("invalid_response", 502);
    return NextResponse.json(publicAuth(data), { headers: { "Cache-Control": "no-store" } });
  } catch { return error("service_unavailable", 503); }
}
