import { NextRequest, NextResponse } from "next/server";
import { authFetch, authenticatedSession, error, publicAuth, sameOrigin } from "@/lib/bff";
import { readSession, writeSession } from "@/lib/session";

export async function POST(request: NextRequest) {
  if (!sameOrigin(request)) return error("forbidden", 403);
  const session = await readSession();
  if (!session?.challengeToken) return error("authentication_failed", 401);
  try {
    const body = await request.json();
    const response = await authFetch("mfa/verify", session.companyId, { challenge_token: session.challengeToken, code: body.code });
    if (!response.ok) return error("authentication_failed", response.status);
    const data = await response.json();
    const next = authenticatedSession(data, session.companyId);
    if (!next) return error("invalid_response", 502);
    await writeSession(next);
    return NextResponse.json(publicAuth(data), { headers: { "Cache-Control": "no-store" } });
  } catch { return error("service_unavailable", 503); }
}
