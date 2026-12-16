export async function GET() {
  const backend = process.env.OSC_REST_BASE_URL || process.env.REST_API_URL;
  try {
    if (backend) {
      const health = await fetch(new URL("/healthz", backend), {
        cache: "no-store",
        redirect: "error",
        signal: AbortSignal.timeout(2000),
      });
      if (health.ok) return Response.json({ status: "ok", service: "osc_site" });
    }
  } catch {
    // A transient backend failure leaves the BFF unready.
  }
  return Response.json({ status: "unavailable" }, { status: 503 });
}
