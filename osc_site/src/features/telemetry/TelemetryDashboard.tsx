"use client";

import { Button } from "@/components/ui/button";
import { NativeSelect } from "@/components/ui/native-select";
import { Field, FieldLabel } from "@/components/ui/field";
import { useEffect, useState } from "react";
import * as Tabs from "@radix-ui/react-tabs";
import { Activity, Clock3, Gauge, RefreshCw, Server } from "lucide-react";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { Alert } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { apiClient, ApiError } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import { chartPoints, formatMemory, metricCharts, MetricsChart, type Metric } from "./MetricsChart";
import { AgentCredentials } from "./AgentCredentials";
import { AgentManagement } from "./AgentManagement";
import type { AgentPermissions, TelemetryData } from "./telemetry-types";

const intervals = [0, 5, 10, 30] as const;
const metrics = Object.keys(metricCharts) as Metric[];
const tabs = { all: "Semua Metrik", cpu: "CPU", memory: "Memori", disk: "Disk", network: "Jaringan" } as const;
const dateTime = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeStyle: "medium" });

function CompanyTelemetry({ companyId }: { companyId: string }) {
  const [interval, setIntervalSeconds] = useState(10);
  const [selection, setSelection] = useState("");
  const [refresh, setRefresh] = useState(0);
  const [result, setResult] = useState<{ agentId: string; data: TelemetryData }>();
  const [error, setError] = useState("");
  const [manage, setManage] = useState(false);
  const [permissions, setPermissions] = useState<AgentPermissions>({ can_create: false, can_delete: false, can_update: false, can_export: false });
  useEffect(() => {
    const controller = new AbortController();
    apiClient<AgentPermissions>("telemetry/options", {
      headers: { "X-Company-ID": companyId }, signal: controller.signal,
    }).then(setPermissions).catch(() => {
      if (!controller.signal.aborted) setPermissions({ can_create: false, can_delete: false, can_update: false, can_export: false });
    });
    return () => controller.abort();
  }, [companyId, refresh]);
  const agents = result?.data.agents ?? [];
  const agentId = agents.find((agent) => agent.agent_id === selection)?.agent_id ?? agents[0]?.agent_id ?? "";
  const selected = agents.find((agent) => agent.agent_id === agentId);
  const samples = result?.agentId === agentId ? result.data.samples : [];
  const points = chartPoints(samples);
  const latest = samples.at(-1)?.metrics;
  const health = latest && latest.memory_total_bytes > 0 && latest.disk_total_bytes > 0
    ? Math.max(0, Math.round(100 - Math.max(latest.cpu_percent, 100 * latest.memory_used_bytes / latest.memory_total_bytes, 100 * latest.disk_used_bytes / latest.disk_total_bytes)))
    : null;

  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    async function load() {
      try {
        const query = agentId ? `?${new URLSearchParams({ agent_id: agentId })}` : "";
        const data = await apiClient<TelemetryData>(`telemetry/latest${query}`, {
          signal: controller.signal,
          headers: { "X-Company-ID": companyId },
        });
        if (controller.signal.aborted) return;
        setResult({ agentId, data });
        setError("");
      } catch (error) {
        if (controller.signal.aborted) return;
        if (error instanceof ApiError && [401, 403].includes(error.status)) {
          setResult(undefined);
          setError("Sesi atau Akses Perusahaan Perlu Diperbarui.");
          return;
        }
        if (error instanceof ApiError && error.status === 404 && agentId) {
          setResult({ agentId: "", data: { agents: [], samples: [] } });
          setSelection("");
          return;
        }
        setError("Metrik Gagal Dimuat. Coba Muat Ulang.");
      }
      if (interval > 0) timer = setTimeout(load, interval * 1000);
    }
    void load();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [companyId, agentId, interval, refresh]);

  const notices = <>
    {selected?.status === "OFFLINE" && !error && <Alert className="agent-notice" variant="warning">
      {selected.credential_active === false
        ? "Kredensial agen tidak aktif. Hubungi administrator perusahaan."
        : selected.uninstalled ? "Layanan telah dihapus dari mesin agen. Kredensial server masih aktif."
        : selected.last_seen_at
          ? "Agen offline. Periksa layanan agen, koneksi HTTPS, dan waktu pengiriman terakhir."
          : "Belum ada sampel. Periksa konfigurasi agen dan koneksi HTTPS."}
    </Alert>}
    {selected && !error && selected.clock_offset_seconds != null && Math.abs(selected.clock_offset_seconds) >= 10 &&
      <Alert className="agent-notice" variant="warning">
        Laporan terakhir {selected.agent_id} menunjukkan jam agen {Math.abs(selected.clock_offset_seconds)} detik lebih {selected.clock_offset_seconds > 0 ? "maju" : "lambat"} dari server.
        {" "}Periksa sinkronisasi waktu di kedua mesin. Latensi jaringan dapat memengaruhi perkiraan.
      </Alert>}
  </>;
  return <>
    <div className="telemetry-controls">
      <SearchableCombobox
        label="Agen"
        options={agents.map((agent) => ({ id: agent.agent_id, name: agent.hostname && agent.hostname !== agent.agent_id ? `${agent.hostname} · ${agent.agent_id}` : agent.agent_id }))}
        value={agentId}
        onChange={setSelection}
      />
      <div className="telemetry-refresh">
        <Badge className={interval ? "telemetry-online" : "telemetry-neutral"}>
          <span className={`telemetry-dot ${interval ? "telemetry-pulse" : ""}`} aria-hidden />
          {interval ? "Otomatis" : "Dijeda"}
        </Badge>
        <Field>
          <FieldLabel htmlFor="telemetry-refresh">Pembaruan Otomatis</FieldLabel>
          <NativeSelect id="telemetry-refresh" value={interval} onChange={(event) => setIntervalSeconds(Number(event.target.value))}>
            {intervals.map((seconds) => <option key={seconds} value={seconds}>{seconds ? `${seconds} dtk` : "OFF"}</option>)}
          </NativeSelect>
        </Field>
        <Button type="button" variant="outline" onClick={() => setRefresh((value) => value + 1)}>
          <RefreshCw size={16} aria-hidden /> Muat Ulang
        </Button>
      </div>
    </div>
    {result && !error && <div className="flex flex-wrap gap-2">
      <Button variant={manage ? "default" : "outline"} aria-expanded={manage} onClick={() => setManage(!manage)}>
        {manage ? "Lihat Metrik" : "Manajemen Agen"}
      </Button>
      <AgentCredentials companyId={companyId} selected={selected} permissions={permissions}
        refresh={() => setRefresh((value) => value + 1)} />
    </div>}
    {manage && result && !error && <AgentManagement notices={notices} agents={agents} companyId={companyId}
      permissions={permissions} selected={selected} select={setSelection} refresh={refresh} />}
    {error && <div className="error" role="alert">{error}</div>}
    {!selected && !error && <Card className="telemetry-empty">
      <Server size={24} aria-hidden />
      <p>{result ? "Belum ada agen yang terdaftar di perusahaan ini." : "Memuat daftar agen…"}</p>
    </Card>}
    {!manage && notices}
    {!manage && selected && <>
      {!error && selected.active_endpoint && <Alert variant={selected.endpoint_role === "secondary" ? "warning" : "default"}>
        <div className="flex min-w-0 flex-wrap items-center gap-2 agent-endpoint">
          <span>{selected.status === "ONLINE" ? "Endpoint aktif" : "Endpoint terakhir"}</span>
          <Badge className="telemetry-neutral">{selected.endpoint_role === "secondary" ? "Cadangan" : "Utama"}</Badge>
          <code className="break-all">{selected.active_endpoint}</code>
        </div>
      </Alert>}
      <Card className="flex flex-wrap items-center gap-x-6 gap-y-2 p-4">
        <div>
          <h2 className="text-sm font-medium">Antrean Terakhir Dilaporkan</h2>
          <strong>{selected.queue_depth == null ? "Belum tersedia" :
            selected.queue_depth.toLocaleString("id-ID") + " sampel"}</strong>
        </div>
        <div>
          <h2 className="text-sm font-medium">Sinkronisasi Terakhir</h2>
          {selected.last_sync_at ? <time dateTime={selected.last_sync_at}>
            {dateTime.format(Date.parse(selected.last_sync_at))}
          </time> : "Belum tersedia"}
        </div>
        <p className="text-sm text-muted-foreground">
          {selected.status === "OFFLINE" ? "Jumlah antrean saat ini baru diketahui ketika agen terhubung kembali." :
            selected.queue_depth == null ? "Versi agen ini belum melaporkan jumlah antrean." :
              "Jumlah sebelum pengiriman ulang pada siklus terakhir."}
        </p>
      </Card>
      <div className="telemetry-kpis">
        <Card className="telemetry-kpi">
          <div><Activity size={17} aria-hidden /><h2>Status Agen</h2></div>
          <Badge className={selected.status === "ONLINE" ? "telemetry-online" : "telemetry-neutral"}>
            <span className="telemetry-dot" aria-hidden />{selected.credential_active === false ? "Dinonaktifkan" : selected.uninstalled ? "Dihapus" : selected.status}
          </Badge>
        </Card>
        <Card className="telemetry-kpi">
          <div><Clock3 size={17} aria-hidden /><h2>Terakhir Terlihat</h2></div>
          {selected.last_seen_at ? <time dateTime={selected.last_seen_at}>{dateTime.format(Date.parse(selected.last_seen_at))}</time> : <strong>—</strong>}
        </Card>
        <Card className="telemetry-kpi">
          <div><Gauge size={17} aria-hidden /><h2>Skor Kesehatan</h2></div>
          <strong>{health !== null && selected.status === "ONLINE" ? `${health}/100` : "—"}</strong>
          <p>Kapasitas tersisa pada sumber daya terpadat</p>
        </Card>
      </div>
      <Tabs.Root defaultValue="all" className="telemetry-trends">
        <div className="telemetry-trends-heading">
          <h2>Tren Metrik</h2>
          {latest && <p>Memori terpakai {formatMemory(latest.memory_used_bytes)} dari {formatMemory(latest.memory_total_bytes)}</p>}
        </div>
        <Tabs.List aria-label="Jenis Metrik" className="telemetry-tabs">
          {Object.entries(tabs).map(([key, label]) => <Tabs.Trigger key={key} value={key}>{label}</Tabs.Trigger>)}
        </Tabs.List>
        <Tabs.Content value="all" className="telemetry-grid">
          {metrics.map((metric) => <MetricsChart key={metric} metric={metric} points={points} />)}
        </Tabs.Content>
        {metrics.map((metric) => (
          <Tabs.Content key={metric} value={metric}><MetricsChart metric={metric} points={points} /></Tabs.Content>
        ))}
      </Tabs.Root>
    </>}
  </>;
}

export function TelemetryDashboard() {
  const companyId = useCompanyStore((state) => state.currentCompanyId);
  return <section className="telemetry-dashboard">
    <header className="studio-section-heading studio-dashboard-heading"><div>
      <h1>Telemetri Sistem</h1>
      <p>Pantau CPU, Memori, Disk, dan Jaringan dari Agen Perusahaan Aktif.</p></div>
    </header>
    {companyId ? <CompanyTelemetry key={companyId} companyId={companyId} /> : <p>Memuat konteks perusahaan…</p>}
  </section>;
}
