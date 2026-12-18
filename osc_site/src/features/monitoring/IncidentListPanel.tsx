"use client";

import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { FieldError } from "@/components/ui/field";
import { apiClient } from "@/lib/api-client";
import { listAlerts } from "./alert-api";
import type { Incident } from "./types";

export async function loadIncidents(request: RequestInit) {
  const rules = await listAlerts("alert-rules", request);
  const monitors = new Map(rules.map(rule => [rule.rule_id, rule.monitor_id]));
  const grouped: Record<string, Incident[]> = {};
  if (rules.some(rule => rule.monitor_id)) {
    for (const incident of await listAlerts("incidents", request)) {
      const id = monitors.get(incident.rule_id);
      if (id) (grouped[id] ??= []).push(incident);
    }
  }
  return grouped;
}

export function IncidentListPanel({ company, incidents, refresh }: {
  company: string; incidents: Incident[] | null; refresh: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function acknowledge(id: string) {
    setBusy(true);
    setError("");
    try {
      await apiClient(`monitoring/incidents/${id}/acknowledge`, {
        method: "POST", headers: { "X-Company-ID": company },
      });
      refresh();
    } catch {
      setError("Konfirmasi gagal. Periksa izin dan status insiden.");
    } finally { setBusy(false); }
  }
  return <section className="space-y-2">
    <h3 className="font-semibold">Insiden monitor</h3>
    {!incidents ? <p>Data insiden tidak tersedia.</p> : !incidents.length ? <p>Belum ada insiden.</p> :
      <ul className="max-h-48 overflow-auto">{incidents.map(item =>
        <li key={item.incident_id} className="flex flex-wrap items-center justify-between gap-2 py-2">
          <time dateTime={item.triggered_at}>{new Date(item.triggered_at).toLocaleString("id-ID")}</time>
          <Badge>{item.status}</Badge>
          {item.status === "TRIGGERED" &&
            <Button variant="outline" disabled={busy} onClick={() => acknowledge(item.incident_id)}>Konfirmasi</Button>}
        </li>)}</ul>}
    <FieldError>{error}</FieldError>
  </section>;
}
