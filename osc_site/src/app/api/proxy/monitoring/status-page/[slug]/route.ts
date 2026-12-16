import { NextRequest, NextResponse } from "next/server";
import { baseUrl } from "@/lib/bff";
export async function GET(_request: NextRequest, { params }: { params: Promise<{ slug: string }> }) {
 const { slug } = await params;
 if (!/^[a-zA-Z0-9_-]{1,100}$/.test(slug)) return NextResponse.json({ error: "not_found" }, { status: 404 });
 try {
  const response = await fetch(`${baseUrl()}/api/v1/monitoring/status-page/${encodeURIComponent(slug)}`, { cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000) });
  if (!response.ok) return NextResponse.json({ error: "unavailable" }, { status: response.status === 404 ? 404 : 503 });
  if (!response.headers.get("content-type")?.includes("application/json")) throw new Error("invalid response");
  return NextResponse.json(await response.json(), { headers: { "Cache-Control": "no-store" } });
 } catch { return NextResponse.json({ error: "unavailable" }, { status: 503 }); }
}
