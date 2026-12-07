import "server-only";
import { createHash } from "node:crypto";
import { NextRequest, NextResponse } from "next/server";
import { tokenExpiry, type Session } from "@/lib/session";

export function baseUrl() {
  const base = process.env.OSC_REST_BASE_URL || process.env.REST_API_URL;
  if (!base) throw new Error("REST base URL unavailable");
  const url = new URL(base);
  if (!["http:", "https:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) throw new Error("invalid REST base URL");
  return url.toString().replace(/\/$/, "");
}
export function sameOrigin(request: NextRequest) {
  try {
    const origin = new URL(request.headers.get("origin") || "");
    return origin.protocol === "https:" && origin.host === request.headers.get("host");
  } catch { return false; }
}
export function error(code: string, status: number) {
  return NextResponse.json({ error: code }, { status, headers: { "Cache-Control": "no-store" } });
}
export async function authFetch(path: string, company: string, payload: object, access?: string) {
  const headers: Record<string, string> = { "Content-Type": "application/json", "X-Company-ID": company };
  if (access) headers.Authorization = `Bearer ${access}`;
  return fetch(`${baseUrl()}/api/v1/auth/${path}`, { method: "POST", headers, body: JSON.stringify(payload), cache: "no-store", redirect: "error", signal: AbortSignal.timeout(8000) });
}
export function authenticatedSession(data: Record<string, unknown>, companyId: string): Session | null {
  if (data.status !== "authenticated" || typeof data.access_token !== "string" || typeof data.refresh_token !== "string") return null;
  const expiresAt = tokenExpiry(data.refresh_token);
  if (expiresAt <= Date.now() / 1000 || tokenExpiry(data.access_token) <= Date.now() / 1000) return null;
  return { companyId, accessToken: data.access_token, refreshToken: data.refresh_token, expiresAt };
}
export function publicAuth(data: Record<string, unknown>) {
  return { status: data.status, notice: data.notice === "recovery_mode" ? data.notice : null, fallback_notice: data.fallback_notice === true, mfa_required: data.mfa_required === true };
}

// Rotasi token disatukan untuk request bersamaan pada proses server yang sama.
const refreshes = new Map<string, Promise<{ session: Session | null; status: number }>>();
export async function refreshSession(session: Session) {
  if (!session.refreshToken) return { session: null, status: 401 };
  const id = createHash("sha256").update(session.refreshToken).digest("hex");
  let pending = refreshes.get(id);
  if (!pending) {
    pending = (async () => {
      try {
        const response = await authFetch("refresh", session.companyId, { refresh_token: session.refreshToken });
        if (!response.ok) return { session: null, status: response.status };
        const rotated = authenticatedSession(await response.json(), session.companyId);
        return { session: rotated, status: rotated ? 200 : 502 };
      } catch { return { session: null, status: 503 }; }
    })();
    refreshes.set(id, pending);
    void pending.finally(() => { setTimeout(() => refreshes.delete(id), 10000).unref(); });
  }
  return pending;
}
