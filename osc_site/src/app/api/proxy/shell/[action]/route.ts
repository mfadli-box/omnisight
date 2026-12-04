import { trustedOrigin } from "@/services/origin";
import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { areasSchema, companiesSchema, editSchema, profileSchema, scopeSchema } from "@/validations/shell.schema";

export const dynamic = "force-dynamic";
const routes = {
  me: ["GET", "auth/me"], companies: ["GET", "tenant/companies"], areas: ["GET", "tenant/areas"],
  switch: ["POST", "tenant/switch"], logout: ["POST", "auth/logout"], profile: ["PATCH", "auth/me"],
} as const;
const session = "omnisight_session";
function reply(body: unknown, status = 200) {
  return NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
}

async function handle(req: NextRequest, { params }: { params: Promise<{ action: string }> }) {
  const action = (await params).action as keyof typeof routes;
  if (!Object.hasOwn(routes, action)) return reply({}, 404);
  const [method, endpoint] = routes[action];
  if (method !== req.method) return reply({}, 405);
  const origin = trustedOrigin(req);
  if (method !== "GET" && !origin) return reply({}, 403);
  const token = req.cookies.get(session)?.value;
  if (!token && action !== "logout") return reply({}, 401);
  const headers = new Headers({ Authorization: "Bearer " + token });
  for (const name of ["X-Company-ID", "X-Area-ID"]) {
    const value = req.headers.get(name);
    if (value && !z.guid().safeParse(value).success) return reply({}, 400);
    if (value) headers.set(name, value);
  }
  let body;
  if (action === "switch" || action === "profile") {
    const schema = action === "switch" ? scopeSchema : editSchema;
    const parsed = schema.safeParse(await req.json().catch(() => null));
    if (!parsed.success) return reply({}, 400);
    body = JSON.stringify(parsed.data);
    headers.set("Content-Type", "application/json");
  }
  let response: Response | undefined;
  try {
    if (token) response = await fetch(new URL("/api/v1/" + endpoint, process.env.INTERNAL_API_URL), {
      method, headers, body, cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000),
    });
    if (action === "logout") {
      // Penghapusan cookie juga berlaku saat layanan pencabutan sesi gagal.
    } else if (!response?.ok) {
      return reply({}, response && [400, 401, 403, 404, 409].includes(response.status) ? response.status : 503);
    } else if (action === "switch") {
      const result = reply({});
      if (response.status !== 204) {
        const { data } = z.object({ data: z.object({ access_token: z.string().min(1).optional() }).optional() })
          .parse(await response.json());
        if (data?.access_token) result.cookies.set(session, data.access_token, {
          httpOnly: true, secure: origin?.startsWith("https://") ?? true, sameSite: "strict", path: "/", maxAge: 3600,
        });
      }
      return result;
    } else if (action === "profile") return reply({});
    else {
      const schema = action === "me" ? profileSchema : action === "areas" ? areasSchema : companiesSchema;
      return reply(schema.parse((await response.json()).data));
    }
  } catch {
    if (action !== "logout") return reply({}, 503);
  }
  const revoked = !token || response?.ok || response?.status === 401;
  const result = reply({ revoked: Boolean(revoked) });
  result.cookies.set(session, "", { path: "/", maxAge: 0, httpOnly: true });
  result.cookies.set("omnisight_mfa", "", { path: "/api/proxy/auth", maxAge: 0, httpOnly: true });
  return result;
}
export { handle as GET, handle as POST, handle as PATCH };
