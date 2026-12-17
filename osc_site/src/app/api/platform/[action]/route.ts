import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { platformCompanyCreateSchema, platformCompanyUpdateSchema, platformTenantSuperAdminSchema } from "@/features/platform/company-schema";
import { error, sameOrigin } from "@/lib/bff";
import { platformFetch } from "@/lib/platform";
import { clearSession, PLATFORM_COOKIE, readSession, tokenExpiry, writeSession } from "@/lib/session";

const login = z.object({
  password: z.string().min(12).max(1024),
  mfa_code: z.string().regex(/^\d{6}$/),
});

export async function POST(request: NextRequest, { params }: { params: Promise<{ action: string }> }) {
  if (!sameOrigin(request)) return error("forbidden", 403);
  const { action } = await params;

  try {
    if (action === "login") {
      const parsed = login.safeParse(await request.json().catch(() => null));
      if (!parsed.success) return error("invalid_request", 400);
      const response = await platformFetch("login", undefined, parsed.data);
      if (!response.ok) return error("authentication_failed", response.status);
      const data = await response.json();
      if (typeof data.access_token !== "string") return error("invalid_response", 502);
      const expiresAt = tokenExpiry(data.access_token);
      if (expiresAt <= Date.now() / 1000) return error("invalid_response", 502);
      await writeSession({ companyId: "platform", accessToken: data.access_token, expiresAt }, PLATFORM_COOKIE);
      return new NextResponse(null, { status: 204, headers: { "Cache-Control": "no-store" } });
    }

    if (action !== "logout" && action !== "companies" && action !== "super-admins") return error("not_found", 404);
    const session = await readSession(PLATFORM_COOKIE);
    if (!session?.accessToken) return error("authentication_failed", 401);

    if (action === "logout") {
      const response = await platformFetch("logout", session.accessToken);
      if (!response.ok && response.status !== 401) return error("logout_failed", response.status);
      await clearSession(PLATFORM_COOKIE);
      return new NextResponse(null, { status: 204, headers: { "Cache-Control": "no-store" } });
    }

    if (action === "super-admins") {
      const parsed = platformTenantSuperAdminSchema.safeParse(await request.json().catch(() => null));
      if (!parsed.success) return error("invalid_request", 400);
      const { company_id, ...payload } = parsed.data;
      const response = await platformFetch(`companies/${company_id}/super-admins`, session.accessToken, payload);
      if (!response.ok) return error("super_admin_creation_failed", response.status);
      return new NextResponse(null, { status: 201, headers: { "Cache-Control": "no-store" } });
    }

    const parsed = platformCompanyCreateSchema.safeParse(await request.json().catch(() => null));
    if (!parsed.success) return error("invalid_request", 400);
    const payload = { ...parsed.data, hris_url: parsed.data.hris_url || undefined };
    const response = await platformFetch("companies", session.accessToken, payload);
    if (!response.ok) return error("company_creation_failed", response.status);
    return new NextResponse(null, { status: 201, headers: { "Cache-Control": "no-store" } });
  } catch {
    return error("service_unavailable", 503);
  }
}

export async function PATCH(request: NextRequest, { params }: { params: Promise<{ action: string }> }) {
  if (!sameOrigin(request)) return error("forbidden", 403);
  const { action } = await params;
  if (action !== "companies") return error("not_found", 404);

  try {
    const session = await readSession(PLATFORM_COOKIE);
    if (!session?.accessToken) return error("authentication_failed", 401);
    const parsed = platformCompanyUpdateSchema.safeParse(await request.json().catch(() => null));
    if (!parsed.success) return error("invalid_request", 400);
    const { company_id, ...payload } = parsed.data;
    const response = await platformFetch(`companies/${company_id}`, session.accessToken, payload, "PATCH");
    if (!response.ok) return error("company_update_failed", response.status);
    return new NextResponse(null, { status: 204, headers: { "Cache-Control": "no-store" } });
  } catch {
    return error("service_unavailable", 503);
  }
}
