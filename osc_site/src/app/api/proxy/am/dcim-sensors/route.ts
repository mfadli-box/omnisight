import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { sensorsSchema } from "@/validations/dcim-sensors.schema";

export async function GET(request: NextRequest) {
  const token = request.cookies.get("omnisight_session")?.value;
  const reply = (status: number, value: unknown = {}) => NextResponse.json(value, {
    status, headers: { "Cache-Control": "private, no-store" },
  });
  if (!token) return reply(401);
  const company = z.guid().safeParse(request.headers.get("X-Company-ID"));
  if (!company.success) return reply(400);
  try {
    const url = new URL("/api/v1/am/dcim-sensors", process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", company.data);
    const response = await fetch(url, { headers: { Authorization: "Bearer " + token },
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000) });
    return response.ok ? reply(200, sensorsSchema.parse(await response.json())) : reply(response.status);
  } catch {
    return reply(503);
  }
}
