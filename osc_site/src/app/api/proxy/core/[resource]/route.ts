import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { locateThreats } from "@/services/threat-geolocation";
import { trustedOrigin } from "@/services/origin";
import { coreResources, pamInput, type Resource } from "@/validations/core.schema";

export const dynamic = "force-dynamic";

function reply(body: unknown, status = 200) {
  return NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
}

async function handle(request: NextRequest, { params }: { params: Promise<{ resource: string }> }) {
  const { resource: requestedResource } = await params;
  if (!Object.hasOwn(coreResources, requestedResource)) return reply({}, 404);
  const resource = requestedResource as Resource;
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply({}, 401);
  const write = request.method === "POST";
  if (write && resource !== "pam") return reply({}, 405);
  if (write && !trustedOrigin(request)) return reply({}, 403);
  const headers = new Headers({ Authorization: "Bearer " + token });
  const endpoint = coreResources[resource];
  let body: string | undefined;

  try {
    const url = new URL(endpoint.path, process.env.INTERNAL_API_URL);
    const company = request.headers.get("X-Company-ID");
    if (resource === "uptime" && !company) return reply({}, 400);
    if (company) {
      if (!z.guid().safeParse(company).success) return reply({}, 400);
      url.searchParams.set("company_id", company);
    }
    if (write) {
      if (!request.headers.get("content-type")?.startsWith("application/json")) return reply({}, 415);
      const reader = request.body?.getReader();
      if (!reader) return reply({}, 400);
      const decoder = new TextDecoder();
      let raw = "";
      let length = 0;
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        length += value.byteLength;
        if (length > 32 * 1024) {
          await reader.cancel();
          return reply({}, 413);
        }
        raw += decoder.decode(value, { stream: true });
      }
      raw += decoder.decode();
      let input: unknown;
      try { input = JSON.parse(raw); } catch { return reply({}, 400); }
      const parsed = pamInput.safeParse(input);
      if (!parsed.success) return reply({}, 400);
      body = JSON.stringify(parsed.data);
      headers.set("Content-Type", "application/json");
    }
    const response = await fetch(url, {
      method: request.method, headers, body, cache: "no-store",
      redirect: "error", signal: AbortSignal.timeout(10000),
    });
    if (!response.ok) return reply({}, response.status < 500 ? response.status : 503);
    if (write) return reply({}, 201);
    const payload: unknown = await response.json();
    if (resource === "threats") {
      const threats = coreResources.threats.schema.safeParse(payload);
      return threats.success ? reply(await locateThreats(threats.data)) : reply({}, 502);
    }
    const parsed = endpoint.schema.safeParse(payload);
    return parsed.success ? reply(parsed.data) : reply({}, 502);
  } catch {
    return reply({}, 503);
  }
}

export { handle as GET, handle as POST };
