import { apiClient } from "@/lib/api-client";
import type { Incident, Monitor } from "./types";

export const metrics = {
  is_up: "Ketersediaan",
  response_time_ms: "Latensi (ms)",
  status_code: "Kode HTTP",
  cpu_percent: "CPU (%)",
  memory_percent: "Memori (%)",
  disk_percent: "Disk (%)",
  network_bytes_sent: "Data terkirim (byte)",
  network_bytes_received: "Data diterima (byte)",
};

export const operators = { gt: ">", gte: "≥", lt: "<", lte: "≤", eq: "=", ne: "≠" };

export type AlertRule = {
  rule_id: string;
  monitor_id: string | null;
  agent_id: string | null;
  metric_type: keyof typeof metrics;
  condition: keyof typeof operators;
  threshold_value: number;
  duration_sec: number;
  is_active: boolean;
};
export type Channel = { channel_id: string; type: string; is_active: boolean };
type Resources = { "alert-rules": AlertRule; incidents: Incident; "notification-channels": Channel };

export async function listAlerts<K extends keyof Resources>(path: K, request: RequestInit) {
  const items: Resources[K][] = [];
  for (let page = 1; ; page++) {
    const result = await apiClient<{ items: Resources[K][]; has_more: boolean }>(
      `monitoring/${path}?page=${page}&page_size=100`, request);
    items.push(...result.items);
    if (!result.has_more || !result.items.length) return items;
  }
}

export async function listMonitors(request: RequestInit) {
  const monitors: Monitor[] = [];
  let page = 1;
  let result: { items: Monitor[]; total: number };
  do {
    result = await apiClient(`monitoring/monitors?page=${page}&page_size=100`, request);
    monitors.push(...result.items);
    page++;
  } while (monitors.length < result.total && result.items.length);

  return monitors;
}
