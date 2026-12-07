export async function GET() {
  const backend = process.env.REST_API_URL;
  try {
    if (backend) {
      const health = await fetch(new URL("/healthz", backend), {
        cache: "no-store",
        redirect: "error",
        signal: AbortSignal.timeout(2000),
      });
      if (health.ok) return Response.json({ status: "ok" });
    }
  } catch {
    // A transient backend failure leaves the BFF unready.
  }
  return Response.json({ status: "unavailable" }, { status: 503 });
}
