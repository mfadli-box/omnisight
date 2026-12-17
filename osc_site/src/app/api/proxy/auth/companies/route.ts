import { NextRequest, NextResponse } from "next/server";
import { z } from "zod";
import { baseUrl, error } from "@/lib/bff";

const suggestions = z.array(z.object({ code: z.string(), name: z.string() })).max(12);
const headers = { "Cache-Control": "no-store" };

export async function GET(request: NextRequest) {
  const q = request.nextUrl.searchParams.get("q")?.trim() ?? "";
  if (!q || q.length > 160 || /\p{Cc}/u.test(q)) return NextResponse.json([], { headers });
  try {
    const response = await fetch(`${baseUrl()}/api/v1/auth/companies?${new URLSearchParams({ q })}`, {
      cache: "no-store", redirect: "error", signal: AbortSignal.timeout(4500),
    });
    if (!response.ok) return error("service_unavailable", 503);
    const result = suggestions.safeParse(await response.json());
    if (!result.success) return error("invalid_response", 502);
    return NextResponse.json(result.data, { headers });
  } catch {
    return error("service_unavailable", 503);
  }
}
