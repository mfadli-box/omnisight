export type Monitor = { monitor_id: string; name: string; type: string; target_url: string; interval_sec: number; timeout_sec: number; is_active: boolean };
export type Metrics = { publication: { slug: string; label: string } | null; monitor_id: string; check_count: number; up_count: number; uptime_percentage: number | null; average_response_time_ms: number | null; latest_check: { is_up: boolean; checked_at: string } | null; history: { day: string; uptime_percentage: number | null; average_response_time_ms: number | null }[] };

export type Incident = {
  incident_id: string;
  rule_id: string;
  status: string;
  triggered_at: string;
  acknowledged_at: string | null;
  resolved_at: string | null;
};

export function monitorStatus(monitor: Monitor, metrics?: Metrics) {
  if (!monitor.is_active) return "Nonaktif";
  const check = metrics?.latest_check;
  if (!check || !(Date.parse(check.checked_at) >= Date.now() - 1000 * Math.max(60, 3 * monitor.interval_sec))) {
    return "Tidak diketahui";
  }
  return check.is_up ? "UP" : "DOWN";
}
