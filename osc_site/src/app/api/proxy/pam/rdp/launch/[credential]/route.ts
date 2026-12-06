import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { trustedOrigin } from "@/services/origin";

export async function POST(request: NextRequest, { params }: { params: Promise<{ credential: string }> }) {
  const headers = { "Cache-Control": "private, no-store" };
  const reply = (status: number) => new NextResponse(null, { status, headers });
  if (!trustedOrigin(request)) return reply(403);
  const token = request.cookies.get("omnisight_session")?.value;
  if (!token) return reply(401);
  const { credential } = await params;
  const company = z.guid().safeParse(request.headers.get("X-Company-ID"));
  if (!company.success || !z.uuid().safeParse(credential).success) return reply(400);
  try {
    const url = new URL("/api/v1/se/pam/credentials/" + credential + "/rdp", process.env.INTERNAL_API_URL);
    url.searchParams.set("company_id", company.data);
    const response = await fetch(url, { method: "POST", headers: { Authorization: "Bearer " + token },
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000) });
    if (!response.ok) return reply(response.status);
    if (response.headers.get("content-type") !== "application/x-rdp") return reply(502);
    const body = await response.arrayBuffer();
    if (body.byteLength > 4096) return reply(502);
    return new NextResponse(body, { headers: { ...headers, "Content-Type": "application/x-rdp",
      "Content-Disposition": 'attachment; filename="omnisight.rdp"', "X-Content-Type-Options": "nosniff" } });
  } catch {
    return reply(503);
  }
}
