import type { NextRequest } from "next/server";

export function trustedOrigin(request: NextRequest) {
  const origin = request.headers.get("origin");
  const configured = process.env.APP_ORIGIN || request.nextUrl.origin;
  const local = process.env.APP_LOCAL_ORIGIN;
  return origin && (origin === configured || (local && origin === local)) ? origin : null;
}
