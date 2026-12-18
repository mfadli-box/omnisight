"use client";

import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { FieldError } from "@/components/ui/field";
import { MonitorForm } from "./MonitorForm";
import { listMonitors } from "./alert-api";
import { loadIncidents } from "./IncidentListPanel";
import { monitorStatus, type Incident } from "./types";
import { useEffect, useState } from "react";

import { apiClient } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import { MonitorDetailDrawer } from "./MonitorDetailDrawer";
import { MonitorTable } from "./MonitorTable";
import type { Metrics, Monitor } from "./types";

type Snapshot = { incidents: Record<string, Incident[]> | null; monitors: Monitor[]; metrics: Record<string, Metrics>; error: string };
const EMPTY: Snapshot = { incidents: null, monitors: [], metrics: {}, error: "" };

async function fetchSnapshot(company: string, signal: AbortSignal): Promise<Snapshot> {
  const request = { headers: { "X-Company-ID": company }, signal };
  const monitors = await listMonitors(request);
  const incidents = loadIncidents(request).catch(() => null);
  const rows = await Promise.allSettled(monitors.map(
    (monitor) => apiClient<Metrics>(`monitoring/monitors/${monitor.monitor_id}/metrics`, request),
  ));
  return {
    incidents: await incidents,
    monitors,
    metrics: Object.fromEntries(rows.flatMap(
      (row, index) => row.status === "fulfilled" ? [[monitors[index].monitor_id, row.value]] : [],
    )),
    error: rows.some((row) => row.status === "rejected") ? "Sebagian metrik tidak tersedia." : "",
  };
}

function UptimeContent({ company }: { company: string | null }) {
  const [{ incidents, monitors, metrics, error }, setSnapshot] = useState(EMPTY);
  const [selected, setSelected] = useState<Monitor | null>(null);
  const [editing, setEditing] = useState<Monitor | null | undefined>(undefined);
  const [revision, setRevision] = useState(0);

  useEffect(() => {
    if (!company) return;
    const controller = new AbortController();
    const { signal } = controller;
    let timer: ReturnType<typeof setTimeout>;
    const refresh = () => {
      void fetchSnapshot(company, signal).then(
        (snapshot) => { if (!signal.aborted) setSnapshot(snapshot); },
        () => { if (!signal.aborted) setSnapshot({ ...EMPTY, error: "Data monitor tidak tersedia." }); },
      ).finally(() => { if (!signal.aborted) timer = setTimeout(refresh, 30_000); });
    };
    refresh();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [company, revision]);

  const values = Object.values(metrics);
  const checks = values.reduce((total, item) => total + item.check_count, 0);
  const up = values.reduce((total, item) => total + item.up_count, 0);
  const latency = values.reduce((total, item) => total + (item.average_response_time_ms ?? 0) * item.check_count, 0);
  const online = monitors.filter((item) => monitorStatus(item, metrics[item.monitor_id]) === "UP").length;
  const down = monitors.filter((item) => monitorStatus(item, metrics[item.monitor_id]) === "DOWN").length;

  const current = monitors.find(item => item.monitor_id === selected?.monitor_id);
  const active = incidents && monitors.flatMap(item => incidents[item.monitor_id] ?? []).filter(i => i.status !== "RESOLVED").length;
  return (
    <main className="studio-dashboard">
      <div className="studio-section-heading studio-dashboard-heading">
        <div>
          <h1 className="text-2xl font-bold">Uptime &amp; Telemetry Monitor</h1>
          <p>Diperbarui setiap 30 detik · periode 30 hari</p>
        </div>
        <Button disabled={!company} onClick={() => setEditing(null)}>Tambah monitor</Button>
      </div>
      <FieldError>{error}</FieldError>
      <div className="studio-metric-grid">
        {[
          ["Ketersediaan", checks ? `${(100 * up / checks).toFixed(2)}%` : "—"],
          ["Latensi rata-rata", checks ? `${(latency / checks).toFixed(0)} ms` : "—"],
          ["Total monitor", `${monitors.length} (${online} UP / ${down} DOWN)`],
          ["Insiden aktif", active ?? "Tidak tersedia"],
        ].map(([label, value]) => (
          <Card key={label} className="studio-section">
            <p>{label}</p><strong className="text-xl">{value}</strong>
          </Card>
        ))}
      </div>
      <Card className="studio-section">
        <h2 className="mb-4 text-lg font-semibold">Daftar monitor</h2>
        <MonitorTable monitors={monitors} metrics={metrics} detail={setSelected} edit={setEditing} />
      </Card>
      {company && current && <MonitorDetailDrawer key={current.monitor_id} company={company} monitor={current}
        metrics={metrics[current.monitor_id]} incidents={incidents ? incidents[current.monitor_id] ?? [] : null}
        refresh={() => setRevision(value => value + 1)} close={() => setSelected(null)} />}
      {company && editing !== undefined && (
        <MonitorForm company={company} monitor={editing} close={() => setEditing(undefined)} saved={() => setRevision((value) => value + 1)} />
      )}
    </main>
  );
}

export default function UptimePage() {
  const company = useCompanyStore((state) => state.currentCompanyId);
  return <UptimeContent key={company} company={company} />;
}
