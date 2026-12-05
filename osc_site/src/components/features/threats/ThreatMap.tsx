import type { Threat } from "@/validations/threats.schema";

export function ThreatMap({ events }: { events: Threat[] }) {
  const points = new Map<string, { label: string; x: number; y: number; count: number }>();
  let located = 0;
  for (const { location } of events) {
    if (!location) continue;
    located++;
    const { latitude, longitude, name } = location;
    const key = latitude + "," + longitude;
    const point = points.get(key);
    if (point) point.count++;
    else points.set(key, { label: name || key, x: longitude + 180, y: 90 - latitude, count: 1 });
  }
  return <section className="panel space-y-3">
    <h2 className="section-title">Peta asal IP sumber</h2>
    <svg viewBox="0 0 360 180" className="w-full rounded-md bg-teal-50" role="img" aria-label={located + " insiden memiliki perkiraan lokasi"}>
      <image href="/maps/world-land.svg" width="360" height="180" />
      {Array.from(points, ([key, point]) => <circle key={key} cx={point.x} cy={point.y} r={2.25} fill="#b43b22" stroke="white" strokeWidth={0.6}>
        <title>{point.label} · {point.count} insiden</title>
      </circle>)}
    </svg>
    <p className="text-sm">{located} dari {events.length} insiden memiliki perkiraan lokasi.</p>
    {points.size > 0 && <ul className="max-h-32 overflow-auto text-sm">
      {Array.from(points, ([key, point]) => <li key={key}>{point.label} · {point.count} insiden</li>)}
    </ul>}
  </section>;
}
