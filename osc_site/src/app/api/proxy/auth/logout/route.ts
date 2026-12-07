import { NextRequest, NextResponse } from "next/server";
import { authFetch, error, refreshSession, sameOrigin } from "@/lib/bff";
import { clearSession, readSession, tokenExpiry, writeSession } from "@/lib/session";

export async function POST(request: NextRequest) {
  if (!sameOrigin(request)) return error("forbidden", 403);
  let session = await readSession();
  if (!session?.accessToken) { await clearSession(); return error("authentication_failed", 401); }
  try {
    if (tokenExpiry(session.accessToken) <= Date.now() / 1000) {
      const refreshed = await refreshSession(session);
      if (!refreshed.session) return error("authentication_failed", refreshed.status);
      session = refreshed.session;
      await writeSession(session);
    }
    const response = await authFetch("logout", session.companyId, {}, session.accessToken);
    if (!response.ok && response.status !== 401 && response.status !== 403) return error("service_unavailable", response.status);
    await clearSession();
    return NextResponse.json({ status: "logged_out" }, { headers: { "Cache-Control": "no-store" } });
  } catch { return error("service_unavailable", 503); }
}
