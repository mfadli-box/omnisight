import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { dockerHosts } from "@/validations/stacks.schema";

export async function GET(request: NextRequest) {
  const reply = (status: number, data: unknown = null) => NextResponse.json(data, {
    status, headers: { "Cache-Control": "private, no-store" },
  });
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply(401);
  const company = z.guid().safeParse(request.headers.get("X-Company-ID"));
  if (!company.success) return reply(400);
  try {
    const url = new URL("/api/v1/ct/hosts", process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", company.data);
    const response = await fetch(url, { headers: { Authorization: "Bearer " + token },
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000) });
    if (!response.ok) return reply(response.status);
    const result = dockerHosts.safeParse(await response.json());
    return result.success ? reply(200, result.data) : reply(502);
  } catch {
    return reply(503);
  }
}
