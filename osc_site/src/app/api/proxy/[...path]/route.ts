import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { installers } from "@/features/telemetry/installers";
import { NextRequest, NextResponse } from "next/server";
import { baseUrl, error, refreshSession, sameOrigin } from "@/lib/bff";
import { clearSession, readSession, tokenExpiry, writeSession } from "@/lib/session";

function sanitize(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sanitize);
  if (value && typeof value === "object") return Object.fromEntries(Object.entries(value).filter(([key]) => !/token|password|secret|authorization|hmac_key/i.test(key)).map(([key, item]) => [key, sanitize(item)]));
  return value;
}

async function proxy(request: NextRequest, { params }: { params: Promise<{ path: string[] }> }) {
  if (!["GET", "HEAD"].includes(request.method) && !sameOrigin(request)) return error("forbidden", 403);
  const { path } = await params;
  if (!path.length || path.some((part) => !/^[a-zA-Z0-9_-]+$/.test(part)) || ["auth", "platform"].includes(path[0].toLowerCase())) return error("not_found", 404);
  const requestedCompany = request.headers.get("x-company-id");
  let session = await readSession();
  if (!session?.accessToken || !session.refreshToken) return error("authentication_failed", 401);
  if (requestedCompany && requestedCompany !== session.companyId) return error("company_access_denied", 403);
  if (tokenExpiry(session.accessToken) <= Date.now() / 1000 + 60) {
    const result = await refreshSession(session);
    if (!result.session) {
      if (result.status === 401 || result.status === 403) await clearSession();
      return error("authentication_failed", result.status);
    }
    session = result.session;
    await writeSession(session);
  }
  // NM01 validates and reloads synchronously. Certbot alone can run for 180 seconds.
  const nginxMutation = !["GET", "HEAD"].includes(request.method) && path[0] === "gateway" && path[1] === "nginx";
  const ssl = nginxMutation && request.method === "POST" && path.length === 5 && path[2] === "hosts" && path[4] === "ssl";
  const pamStart = request.method === "POST" && path.join("/") === "pam/sessions/start";
  const dmsUpload = request.method === "POST" && path.length === 4 && path[0] === "dms" && path[1] === "documents" && path[3] === "versions";
  const dmsDownload = request.method === "GET" && path.length === 4 && path[0] === "dms" && path[1] === "documents" && path[3] === "download";
  const reportDownload = request.method === "GET" && path.length === 4 && ((path[0] === "reports" && path[1] === "jobs") || (path[0] === "siem" && path[1] === "blacklist-archives")) && path[3] === "download";
  const timeout = AbortSignal.timeout(ssl ? 240_000 : nginxMutation ? 75_000 : dmsUpload || dmsDownload || reportDownload ? 90_000 : pamStart ? 40_000 : 10_000);
  try {
    const url = new URL(`${baseUrl()}/api/v1/${path.map(encodeURIComponent).join("/")}`);
    url.search = request.nextUrl.search;
    const headers = new Headers({ Authorization: `Bearer ${session.accessToken}`, "X-Company-ID": session.companyId });
    if (path[0] === "telemetry" && path[1] === "installers") {
      const item = installers.find(entry => entry.platform === path[2]);
      if (!item || path.length !== 3 || request.method !== "GET") return error("not_found", 404);
      const access = await fetch(`${baseUrl()}/api/v1/telemetry/options`, {
        headers, cache: "no-store", redirect: "error", signal: timeout,
      });
      if (!access.ok) return error("access_denied", access.status);
      const bytes = await readFile(`installers/${item.filename}`);
      if (createHash("sha256").update(bytes).digest("hex") !== item.sha256) return error("invalid_package", 503);
      return new NextResponse(new Uint8Array(bytes), { headers: {
        "Content-Type": "application/zip", "Content-Disposition": `attachment; filename="${item.filename}"`,
        "Cache-Control": "private, no-store", "X-Content-Type-Options": "nosniff",
      } });
    }
    const contentType = request.headers.get("content-type");
    if (contentType) headers.set("Content-Type", contentType);
    const body = ["GET", "HEAD"].includes(request.method) ? undefined : await request.arrayBuffer();
    if (body && body.byteLength > (dmsUpload ? 25 * 1024 * 1024 + 64 * 1024 : 1024 * 1024)) return error("body_too_large", 413);
    const upstream = await fetch(url, { method: request.method, headers, body, redirect: "error", cache: "no-store", signal: timeout });
    if (upstream.status === 401 || upstream.status === 403) return error(upstream.status === 401 ? "authentication_failed" : "company_access_denied", upstream.status);
    const issueKey = request.method === "POST" && /^telemetry\/agents(?:\/[a-zA-Z0-9_-]+\/rotate)?$/.test(path.join("/"));
    if (issueKey) {
      if (!upstream.ok) return error("credential_failed", upstream.status);
      const data = await upstream.json();
      if (typeof data.hmac_key !== "string" || !/^[a-f0-9]{64}$/.test(data.hmac_key)) return error("invalid_response", 502);
      return new NextResponse(data.hmac_key, { status: upstream.status, headers: {
        "Content-Type": "application/octet-stream", "Content-Disposition": 'attachment; filename="hmac_key"',
        "Cache-Control": "private, no-store", "X-Content-Type-Options": "nosniff",
      } });
    }
    if (upstream.status === 204 || request.method === "HEAD") return new NextResponse(null, { status: upstream.status, headers: { "Cache-Control": "no-store" } });
    if ((dmsDownload || reportDownload) && upstream.ok && upstream.body) {
      const responseHeaders = new Headers({ "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" });
      for (const name of ["content-type", "content-length", "content-disposition"]) {
        const value = upstream.headers.get(name);
        if (value) responseHeaders.set(name, value);
      }
      return new NextResponse(upstream.body, { status: upstream.status, headers: responseHeaders });
    }
    if (!upstream.headers.get("content-type")?.toLowerCase().includes("application/json")) return error("invalid_response", 502);
    return NextResponse.json(sanitize(await upstream.json()), { status: upstream.status, headers: { "Cache-Control": "no-store" } });
  } catch {
    return nginxMutation && timeout.aborted ? error("upstream_timeout", 504) : error("service_unavailable", 503);
  }
}
export const GET = proxy;
export const HEAD = proxy;
export const POST = proxy;
export const PUT = proxy;
export const PATCH = proxy;
export const DELETE = proxy;
