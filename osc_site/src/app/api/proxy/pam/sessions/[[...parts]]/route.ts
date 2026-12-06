import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { pamSessions, recordingCursor, recordingPage } from "@/validations/pam.schema";

export async function GET(request: NextRequest, { params }: { params: Promise<{ parts?: string[] }> }) {
  const reply = (status: number, data: unknown = null) => NextResponse.json(data, {
    status, headers: { "Cache-Control": "private, no-store" },
  });
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply(401);
  const company = z.guid().safeParse(request.headers.get("X-Company-ID"));
  if (!company.success) return reply(400);
  const { parts = [] } = await params;
  const recording = parts.length === 2 && z.uuid().safeParse(parts[0]).success && parts[1] === "recording";
  if (parts.length && !recording) return reply(404);
  const after = request.nextUrl.searchParams.get("after");
  if (after !== null && (!recording || !/^\d{1,12}$/.test(after) || !recordingCursor.safeParse(Number(after)).success)) return reply(400);
  try {
    const url = new URL("/api/v1/se/pam/sessions" + (recording ? "/" + parts.join("/") : ""), process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", company.data);
    if (after !== null) url.searchParams.set("after", after);
    const response = await fetch(url, { headers: { Authorization: "Bearer " + token },
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(16000) });
    if (!response.ok) return reply(response.status);
    const result = (recording ? recordingPage : pamSessions).safeParse(await response.json());
    return result.success ? reply(200, result.data) : reply(502);
  } catch {
    return reply(503);
  }
}
