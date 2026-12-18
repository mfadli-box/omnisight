import { NextRequest, NextResponse } from "next/server";
import { baseUrl } from "@/lib/bff";
export async function GET(_request: NextRequest, { params }: { params: Promise<{ slug: string }> }) {
 const { slug } = await params;
 if (!/^[a-f0-9]{8}-(?:[a-f0-9]{4}-){3}[a-f0-9]{12}$/i.test(slug)) return NextResponse.json({ error: "not_found" }, { status: 404 });
 try {
  const response = await fetch(`${baseUrl()}/api/v1/monitoring/status-page/${encodeURIComponent(slug)}`, { cache: "no-store", redirect: "error", signal: AbortSignal.timeout(10000) });
  if (!response.ok) return NextResponse.json({ error: "unavailable" }, { status: response.status === 404 ? 404 : 503 });
  if (!response.headers.get("content-type")?.includes("application/json")) throw new Error("invalid response");
  const { name, status } = await response.json();
  if (typeof name !== "string" || !["UP", "DOWN", "UNKNOWN"].includes(status)) throw new Error("invalid status");
  return NextResponse.json({ name, status }, { headers: { "Cache-Control": "no-store" } });
 } catch { return NextResponse.json({ error: "unavailable" }, { status: 503 }); }
}
