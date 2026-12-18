"use client";

import { useEffect, useState } from "react";
import { Activity, Gauge, Radio, RadioTower } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { CellText, DataTable } from "@/components/ui/data-table";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { apiClient } from "@/lib/api-client";
import { chartPoints, MetricsChart } from "@/features/telemetry/MetricsChart";
import { telemetrySchema, type TelemetryData } from "@/features/telemetry/telemetry-types";
import type { ColumnDef } from "@tanstack/react-table";

type Agent = TelemetryData["agents"][number];
type Samples = TelemetryData["samples"];

const dateTime = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeStyle: "short" });
const percentage = new Intl.NumberFormat("id-ID", { style: "percent", maximumFractionDigits: 1 });
const columns: ColumnDef<Agent>[] = [
  { accessorKey: "agent_id", header: "Agen" },
  { accessorKey: "hostname", header: "Host", cell: ({ row }) => <CellText>{row.original.hostname ?? "—"}</CellText> },
  { accessorKey: "status", header: "Status", cell: ({ row }) => {
    const isOnline = row.original.status === "ONLINE";
    return <Badge className={isOnline ? "telemetry-online" : "telemetry-neutral"}>
      <span className="telemetry-dot" aria-hidden="true" />{isOnline ? "Online" : "Offline"}
    </Badge>;
  } },
  { accessorKey: "last_seen_at", header: "Terakhir Aktif", cell: ({ row }) => {
    const value = row.original.last_seen_at;
    return value ? <time dateTime={value}>{dateTime.format(new Date(value))}</time> : "—";
  } },
];

function AgentTrend({ agentId }: { agentId: string }) {
  const [samples, setSamples] = useState<Samples>();
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    const query = new URLSearchParams({ agent_id: agentId });
    apiClient<unknown>(`telemetry/metrics?${query}`, { signal: controller.signal })
      .then((response) => {
        if (!controller.signal.aborted) setSamples(telemetrySchema.parse(response).samples);
      })
      .catch(() => { if (!controller.signal.aborted) setFailed(true); });
    return () => controller.abort();
  }, [agentId]);

  if (failed) return <p className="studio-trend-empty" role="status">Tren Agen Tidak Dapat Dimuat.</p>;
  if (!samples) return <p className="studio-trend-empty" role="status">Memuat Sampel Agen…</p>;
  return <MetricsChart metric="cpu" points={chartPoints(samples)} className="studio-trend-chart" />;
}

export function Dashboard() {
  const [agents, setAgents] = useState<Agent[]>();
  const [unavailable, setUnavailable] = useState(false);
  const [selection, setSelection] = useState("");

  useEffect(() => {
    const controller = new AbortController();
    apiClient<unknown>("telemetry/metrics", { signal: controller.signal })
      .then((response) => {
        if (!controller.signal.aborted) setAgents(telemetrySchema.parse(response).agents);
      })
      .catch(() => { if (!controller.signal.aborted) setUnavailable(true); });
    return () => controller.abort();
  }, []);

  const online = agents?.filter((agent) => agent.status === "ONLINE").length ?? 0;
  const selected = agents?.find((agent) => agent.agent_id === selection) ?? agents?.[0];
  const cards = [
    { label: "Agen Terdaftar", value: agents?.length, icon: RadioTower },
    { label: "Agen Online", value: agents ? online : undefined, icon: Activity },
    { label: "Agen Offline", value: agents ? agents.length - online : undefined, icon: Radio },
    { label: "Proporsi Agen Online", value: agents?.length ? percentage.format(online / agents.length) : undefined, icon: Gauge },
  ];

  return <div className="studio-dashboard">
    <header className="studio-section-heading studio-dashboard-heading"><h1>Ringkasan</h1></header>
    {unavailable ? <Card className="studio-trend-empty"><p role="status">Telemetri Tidak Tersedia Untuk Ruang Kerja Ini.</p></Card> : <>
      <div className="studio-metric-grid">
        {cards.map(({ label, value, icon: Icon }) => (
          <Card className="studio-metric-card" data-slot="card" key={label}>
            <div data-slot="card-header">
              <span className="studio-metric-icon"><Icon size={16} aria-hidden="true" /></span>
              <h2>{label}</h2>
            </div>
            <strong data-slot="card-content">{value ?? (agents ? "—" : "…")}</strong>
          </Card>
        ))}
      </div>
      <Card className="studio-section" aria-labelledby="dashboard-trend">
        <div className="studio-section-heading">
          <div><h2 id="dashboard-trend">Tren Agen</h2><p>Penggunaan CPU dari maksimal 60 sampel terbaru.</p></div>
          {selected && (agents && agents.length > 1
            ? <SearchableCombobox label="Pilih Agen"
                options={agents.map((agent) => ({ id: agent.agent_id, name: agent.hostname || agent.agent_id }))}
                value={selected.agent_id} onChange={setSelection} />
            : <Badge className="studio-agent-badge"><RadioTower size={14} aria-hidden="true" />{selected.agent_id}</Badge>)}
        </div>
        {selected ? <AgentTrend key={selected.agent_id} agentId={selected.agent_id} />
          : <p className="studio-trend-empty" role="status">{agents ? "Belum ada agen terdaftar." : "Memuat daftar agen…"}</p>}
      </Card>
      <Card className="studio-section" aria-labelledby="dashboard-agents">
        <div className="studio-section-heading"><h2 id="dashboard-agents">Daftar Agen</h2></div>
        <DataTable columns={columns} data={agents ?? []} loading={!agents} filename="agen" canExport={false} />
      </Card>
    </>}
  </div>;
}
