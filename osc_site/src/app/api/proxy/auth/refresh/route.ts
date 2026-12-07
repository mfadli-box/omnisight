import { NextRequest, NextResponse } from "next/server";
import { error, refreshSession, sameOrigin } from "@/lib/bff";
import { clearSession, readSession, tokenExpiry, writeSession } from "@/lib/session";

export async function POST(request: NextRequest) {
  if (!sameOrigin(request)) return error("forbidden", 403);
  const session = await readSession();
  if (!session?.refreshToken || !session.accessToken) return error("authentication_failed", 401);
  if (tokenExpiry(session.accessToken) > Date.now() / 1000 + 60) return NextResponse.json({ status: "authenticated" }, { headers: { "Cache-Control": "no-store" } });
  const result = await refreshSession(session);
  if (!result.session) {
    if (result.status === 401 || result.status === 403) await clearSession();
    return error("authentication_failed", result.status);
  }
  await writeSession(result.session);
  return NextResponse.json({ status: "authenticated" }, { headers: { "Cache-Control": "no-store" } });
}
