import { NextRequest, NextResponse } from "next/server";
import { companies } from "@/lib/companies";

const actions = new Set(["login", "refresh", "mfa", "logout"]);
const cookieOptions = { httpOnly: true, secure: true, sameSite: "strict" as const, path: "/" };
export async function POST(request: NextRequest, { params }: { params: Promise<{ action: string }> }) {
  const { action } = await params;
  if (!actions.has(action)) return NextResponse.json({ error: "not_found" }, { status: 404 });
  const origin = request.headers.get("origin");
  const host = request.headers.get("host");
  try {
    if (!origin || !host || new URL(origin).host !== host || new URL(origin).protocol !== "https:") throw new Error("origin");
  } catch { return NextResponse.json({ error: "forbidden" }, { status: 403 }); }
  let body: Record<string, unknown>;
  try { body = await request.json(); } catch { return NextResponse.json({ error: "invalid_request" }, { status: 400 }); }
  const companyId = action === "login" ? body.companyId : request.cookies.get("company_id")?.value;
  if (typeof companyId !== "string" || !companies().some(c => c.id === companyId)) return NextResponse.json({ error: "invalid_company" }, { status: 403 });
  const base = process.env.REST_API_URL;
  if (!base) return NextResponse.json({ error: "service_unavailable" }, { status: 503 });
  let payload: Record<string, unknown> = {};
  if (action === "login") payload = { username: body.username, password: body.password, recovery_password: body.recoveryPassword || "" };
  if (action === "refresh") payload = { refresh_token: request.cookies.get("refresh_token")?.value };
  if (action === "mfa") payload = { challenge_token: request.cookies.get("mfa_token")?.value, code: body.code };
  const headers: Record<string, string> = { "Content-Type": "application/json", "X-Company-ID": companyId };
  if (action === "logout") headers.Authorization = `Bearer ${request.cookies.get("access_token")?.value || ""}`;
  try {
    const endpoint = action === "mfa" ? "mfa/verify" : action;
    const upstream = await fetch(`${base.replace(/\/$/, "")}/api/v1/auth/${endpoint}`, { method: "POST", headers, body: JSON.stringify(payload), cache: "no-store", signal: AbortSignal.timeout(8000), redirect: "error" });
    if (action === "logout" && upstream.ok) {
      const response = NextResponse.json({ status: "logged_out" });
      for (const name of ["access_token", "refresh_token", "mfa_token", "company_id"]) response.cookies.set(name, "", { ...cookieOptions, maxAge: 0 });
      return response;
    }
    const data = await upstream.json();
    if (!upstream.ok) return NextResponse.json({ error: "authentication_failed" }, { status: upstream.status });
    if (action === "login" && !["authenticated", "mfa_required", "recovery_required"].includes(data.status)) return NextResponse.json({ error: "invalid_response" }, { status: 502 });
    const response = NextResponse.json({
      status: data.status,
      notice: data.notice ?? null,
      fallback_notice: data.fallback_notice === true,
      mfa_required: data.mfa_required === true || data.status === "mfa_required",
    });
    response.headers.set("Cache-Control", "no-store");
    if (data.status === "authenticated" && typeof data.access_token === "string" && typeof data.refresh_token === "string") {
      response.cookies.set("access_token", data.access_token, { ...cookieOptions, maxAge: 900 });
      response.cookies.set("refresh_token", data.refresh_token, { ...cookieOptions, maxAge: 604800 });
      response.cookies.set("mfa_token", "", { ...cookieOptions, maxAge: 0 });
      response.cookies.set("company_id", companyId, { ...cookieOptions, maxAge: 604800 });
    } else if (data.status === "mfa_required" && typeof data.challenge_token === "string") {
      response.cookies.set("mfa_token", data.challenge_token, { ...cookieOptions, maxAge: 180 });
      response.cookies.set("company_id", companyId, { ...cookieOptions, maxAge: 180 });
    }
    return response;
  } catch { return NextResponse.json({ error: "service_unavailable" }, { status: 503 }); }
}
