import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";

const ticketResponse = z.object({ ticket: z.uuid() });

export async function POST(request: NextRequest, { params }: { params: Promise<{ credential: string }> }) {
  const reply = (status: number, body: unknown = {}) =>
    NextResponse.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
  if (!trustedOrigin(request)) return reply(403);
  const session = request.cookies.get("omnisight_session")?.value;
  if (!session) return reply(401);
  const { credential } = await params;
  if (!z.uuid().safeParse(credential).success) return reply(400);
  try {
    const url = new URL("/api/v1/pam/ssh/ticket", process.env.INTERNAL_API_URL);
    const company = request.headers.get("X-Company-ID");
    if (company !== null) {
      if (!z.guid().safeParse(company).success) return reply(400);
      url.searchParams.set("company_id", company);
    }
    const response = await fetch(url, {
      method: "POST", headers: { Authorization: "Bearer " + session, "Content-Type": "application/json" },
      body: JSON.stringify({ credential_id: credential }), redirect: "error", cache: "no-store",
      signal: AbortSignal.timeout(10000),
    });
    if (!response.ok) return reply(response.status >= 500 ? 503 : response.status);
    const result = ticketResponse.safeParse(await response.json());
    return result.success ? reply(200, result.data) : reply(502);
  } catch {
    return reply(503);
  }
}
