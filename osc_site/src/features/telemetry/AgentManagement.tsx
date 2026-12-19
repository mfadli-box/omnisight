"use client";

import { saveAs } from "file-saver";
import { installers, latestVersion } from "./installers";
import { useEffect, useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { SettingsDialog } from "@/features/settings/SettingsUi";
import { apiClient, ApiError } from "@/lib/api-client";
import type { AgentPermissions, TelemetryData } from "./telemetry-types";

type Agent = TelemetryData["agents"][number];
type Plan = { primary: string; secondary: string | null };
type EventRow = {
  created_at: string; action_type: string; previous_version: string | null; version: string | null;
  previous_origin?: string | null; previous_role: string | null; role: string | null; origin: string | null;
  primary_origin: string | null; secondary_origin: string | null;
};
type History = { plan: Plan | null; events: EventRow[] };
const events: Record<string, string> = {
  AGENT_REGISTER: "Registrasi", AGENT_ROTATE: "Rotasi Kunci", AGENT_REVOKE: "Pencabutan",
  AGENT_UNINSTALL: "Penghapusan Layanan", AGENT_INSTALL: "Instalasi", AGENT_UPGRADE: "Upgrade", AGENT_VERSION_SEEN: "Versi Pertama Terlihat",
  AGENT_VERSION_CHANGED: "Perubahan Versi", AGENT_ENDPOINT_PLANNED: "Rencana Endpoint",
  AGENT_ENDPOINT_CHANGED: "Perubahan Endpoint",
};
const modes = { windows_service: "Layanan Windows", systemd: "systemd", container: "Kontainer", process: "Proses" };
const role = (value?: string | null) => value === "primary" ? "Utama" : value === "secondary" ? "Cadangan" : "—";
const displayTime = (value?: string | null) => value ? new Date(value).toLocaleString("id-ID") : "—";
const eventColumns: ColumnDef<EventRow>[] = [
  { accessorKey: "created_at", header: "Waktu", cell: ({ row }) => displayTime(row.original.created_at) },
  { id: "event", header: "Peristiwa", accessorFn: e => events[e.action_type] ?? e.action_type },
  { id: "detail", header: "Rincian", accessorFn: e => {
    if (e.version) return [e.previous_version, e.version].filter(Boolean).join(" → ");
    if (e.primary_origin) return [e.primary_origin, e.secondary_origin].filter(Boolean).join(" / ");
    if (e.origin) {
      const current = role(e.role) + " · " + e.origin;
      return e.previous_role ? `${role(e.previous_role)} · ${e.previous_origin ?? "—"} → ${current}` : current;
    }
    return "—";
  } },
];

function delivery(agent: Agent) {
  if (agent.credential_active === false) return "Dinonaktifkan";
  if (agent.uninstalled) return "Dihapus";
  if (!agent.last_seen_at) return "Belum Ada Laporan";
  if (agent.status === "OFFLINE") return "Offline";
  if (agent.delivery_age_seconds == null) return "Belum Diketahui";
  return agent.delivery_age_seconds > 150 ? "Terlambat" : "Normal";
}

function upgrade(agent: Agent) {
  const info = agent.agent_info;
  if (!info || !/^A\d+(\.\d+)*$/.test(info.version)) return "Belum Diketahui";
  if (agent.credential_active === false || agent.uninstalled) return "—";
  const parts = info.version.slice(1).split(".").map(Number);
  const latest = latestVersion.slice(1).split(".").map(Number);
  for (let i = 0; i < Math.max(parts.length, latest.length); i++) {
    const diff = (parts[i] ?? 0) - (latest[i] ?? 0);
    if (diff > 0) return "Lebih Baru";
    if (diff < 0) {
      if (info.mode === "container") return "Perbarui Image";
      return info.version === "A3.5" && ["windows_service", "systemd"].includes(info.mode)
        ? "Upgrade Tersedia" : "Periksa Kompatibilitas";
    }
  }
  return "Terkini";
}

function AgentHealth({ agent }: { agent: Agent }) {
  const offset = agent.clock_offset_seconds;
  const age = agent.delivery_age_seconds;
  const state = delivery(agent);
  return <div className="grid gap-4 text-sm md:grid-cols-3">
    <div><h3 className="font-medium">Kesehatan Pengiriman</h3>
      <Badge className={state === "Normal" ? "telemetry-online" : "telemetry-neutral"}>{state}</Badge>
      <p>{age == null ? "Belum ada sampel langsung." : `Umur laporan saat dimuat · ${age.toLocaleString("id-ID")} detik`}</p>
      <p>Terlambat setelah 150 detik. Periksa layanan di mesin agen bila pengiriman berhenti.</p>
    </div>
    <div><h3 className="font-medium">Sinkronisasi Waktu</h3>
      <Badge className={offset != null && Math.abs(offset) >= 10 ? "text-amber-600" : "telemetry-neutral"}>
        {offset == null ? "Belum Diketahui" : Math.abs(offset) >= 10 ? "Perlu Diperiksa" : "Dalam Batas"}
      </Badge>
      {offset != null && <p>Selisih terakhir · {offset > 0 ? "+" : ""}{offset} detik</p>}
      <p>Perkiraan dari laporan terakhir. Latensi jaringan dapat memengaruhi hasil.</p>
    </div>
    <div><h3 className="font-medium">Versi Terbaru</h3>
      <Badge className="telemetry-neutral">{latestVersion} · {upgrade(agent)}</Badge>
      <p>Versi terlapor · {agent.agent_info?.version ?? "—"}</p>
      {upgrade(agent) === "Upgrade Tersedia" && <p>Gunakan paket x64 yang sesuai di Daftar Agen. Jalankan upgrade di mesin agen.</p>}
    </div>
  </div>;
}

function validOrigin(value: string) {
  try {
    const url = new URL(value);
    return value.length <= 300 && /^https:\/\/[^/?#@\\\s]+$/.test(value) &&
      !!url.hostname && !url.username && !url.password;
  } catch { return false; }
}

function PlanDialog({ agent, plan, companyId, close, saved }: {
  agent: Agent; plan: Plan | null; companyId: string; close: () => void; saved: () => void;
}) {
  const [primary, setPrimary] = useState(plan?.primary ?? agent.agent_info?.primary ?? "");
  const [secondary, setSecondary] = useState(plan ? plan.secondary ?? "" : agent.agent_info?.secondary ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const format = "Gunakan origin HTTPS tanpa path, kredensial, kueri atau fragmen.";
  const first = validOrigin(primary) ? "" : format;
  const second = !secondary ? "" : !validOrigin(secondary) ? format :
    !first && new URL(primary).origin === new URL(secondary).origin ? "Gunakan origin yang berbeda." : "";

  async function save() {
    if (first || second || busy) return;
    setBusy(true);
    setError("");
    try {
      await apiClient(`telemetry/agents/${agent.agent_id}/endpoint-plan`, {
        method: "POST", headers: { "Content-Type": "application/json", "X-Company-ID": companyId },
        body: JSON.stringify({ primary, secondary: secondary || null }),
      });
      saved();
    } catch (e) {
      setError(e instanceof ApiError && e.status === 403 ? "Izin ubah MS01 diperlukan." : "Rencana gagal disimpan. Periksa kedua alamat dan status kredensial.");
    } finally { setBusy(false); }
  }

  return <SettingsDialog busy={busy} close={close} title="Rencana Endpoint"
    description={`Agen ${agent.agent_id}. Setelah menyimpan, terapkan alamat secara lokal di mesin agen.`}>
    <div className="grid gap-4">
      {([["Utama", primary, setPrimary, first], ["Cadangan (Opsional)", secondary, setSecondary, second]] as const)
        .map(([label, value, setter, warning], index) => <Field key={label}>
          <FieldLabel htmlFor={`origin-${index}`}>Endpoint {label}</FieldLabel>
          <Input id={`origin-${index}`} value={value} disabled={busy} placeholder="https://host.example.org:8443"
            onChange={e => setter(e.target.value.trim())} aria-invalid={!!warning}
            aria-describedby={warning ? `origin-error-${index}` : undefined} />
          {warning && <FieldError id={`origin-error-${index}`}>{warning}</FieldError>}
        </Field>)}
      {error && <p role="alert">{error}</p>}
      <Button disabled={busy || !!first || !!second} onClick={save}>Simpan Rencana</Button>
    </div>
  </SettingsDialog>;
}

type Props = {
  notices: React.ReactNode; agents: Agent[]; selected?: Agent; permissions: AgentPermissions; companyId: string;
  select: (id: string) => void; refresh: number;
};

function AgentDetails({ agent, permissions, companyId, refresh }: Pick<Props, "companyId" | "permissions" | "refresh"> & { agent: Agent }) {
  const [history, setHistory] = useState<History>();
  const [error, setError] = useState(false);
  const [editing, setEditing] = useState(false);
  const [revision, setRevision] = useState(0);
  const [transitionsOnly, setTransitionsOnly] = useState(false);
  const transitions = history?.events.filter(e => e.action_type === "AGENT_ENDPOINT_CHANGED" &&
    e.previous_role && e.role && e.previous_role !== e.role) ?? [];
  const info = agent.agent_info;
  useEffect(() => {
    const controller = new AbortController();
    apiClient<History>(`telemetry/agents/${agent.agent_id}/history`, {
      headers: { "X-Company-ID": companyId }, signal: controller.signal,
    }).then(value => {
      if (!controller.signal.aborted) { setHistory(value); setError(false); }
    }).catch(() => { if (!controller.signal.aborted) setError(true); });
    return () => controller.abort();
  }, [agent.agent_id, companyId, revision, refresh, agent.endpoint_role, info?.version, agent.credential_active]);

  return <Card className="min-w-0 space-y-4 agent-panel">
    <div className="flex flex-wrap items-center justify-between gap-2">
      <h2 className="break-all font-semibold">Detail Agen · {agent.agent_id}</h2>
      {permissions.can_update && agent.credential_active && history && !error &&
        <Button variant="outline" onClick={() => setEditing(true)}>Atur Endpoint</Button>}
    </div>
    <AgentHealth agent={agent} />
    {info?.version === latestVersion && (info.mode === "windows_service" || info.mode === "systemd") &&
      agent.credential_active && !agent.uninstalled && <details className="text-sm">
      <summary className="cursor-pointer font-medium">Diagnostik Lokal</summary>
      <p>Jalankan di folder paket {latestVersion} pada mesin agen dengan hak administrator.</p>
      <code className="break-all">{info.mode === "windows_service" ? ".\\Setup-Agent.ps1 -Mode Diagnose" : "sudo bash setup-agent.sh diagnose"}</code>
      <p>Periksa layanan, waktu dan HTTPS kedua jalur. HTTP 405 pada HEAD masih memerlukan konfirmasi pengiriman melalui status.</p>
    </details>}
    {error ? <p role="alert">Riwayat gagal dimuat. Gunakan Muat Ulang.</p> : !history ? <p>Memuat riwayat…</p> : <>
      <div className="grid gap-3 text-sm md:grid-cols-2">
        <div><h3 className="font-medium">Konfigurasi Terakhir Dilaporkan</h3>
          {info ? <><p className="break-all">Utama · {info.primary}</p><p className="break-all">Cadangan · {info.secondary || "Tidak diatur"}</p></> :
            <p>Belum dilaporkan. Memerlukan agen A3.3 atau lebih baru.</p>}
          <p className="break-all">Jalur terakhir · {agent.active_endpoint ?? "—"}</p>
        </div>
        <div><h3 className="font-medium">Rencana Administrator</h3>
          {history.plan ? <><p className="break-all">Utama · {history.plan.primary}</p>
            <p className="break-all">Cadangan · {history.plan.secondary || "Tidak diatur"}</p>
            <p>Terapkan secara lokal dengan path <code>/api/v1/telemetry/ingest</code>.</p></> : <p>Belum ada rencana.</p>}
        </div>
      </div>
      <h3 className="font-medium">Riwayat Agen · 100 Peristiwa Terakhir</h3>
      <Button variant={transitionsOnly ? "default" : "outline"} aria-pressed={transitionsOnly}
        onClick={() => setTransitionsOnly(!transitionsOnly)}>Perpindahan Endpoint ({transitions.length})</Button>
      {transitionsOnly && !transitions.length && <p>Belum ada perpindahan antara jalur utama dan cadangan dalam riwayat ini.</p>}
      <DataTable key={String(transitionsOnly)} columns={eventColumns} data={transitionsOnly ? transitions : history.events} canExport={permissions.can_export}
        tableLabel="Riwayat Agen" filename={`riwayat-${agent.agent_id}`} />
      {editing && <PlanDialog agent={agent} plan={history.plan} companyId={companyId} close={() => setEditing(false)}
        saved={() => { setEditing(false); setRevision(n => n + 1); }} />}
    </>}
  </Card>;
}

function InstallerDownloads({ companyId }: { companyId: string }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  async function download(item: typeof installers[number]) {
    setBusy(true);
    setError(false);
    try {
      const response = await fetch(`/api/proxy/telemetry/installers/${item.platform}`, {
        headers: { "X-Company-ID": companyId },
      });
      if (!response.ok || response.headers.get("Content-Type") !== "application/zip") throw new Error();
      saveAs(await response.blob(), item.filename);
    } catch { setError(true); } finally { setBusy(false); }
  }
  return <div className="flex flex-wrap items-center gap-2">
    {installers.map(item => <Button key={item.platform} variant="outline" disabled={busy}
      onClick={() => download(item)}>Unduh {item.label}</Button>)}
    <details className="min-w-0 text-sm">
      <summary className="cursor-pointer">SHA-256 Paket {latestVersion}</summary>
      {installers.map(item => <p key={item.platform}>{item.label} · <code className="break-all">{item.sha256}</code></p>)}
    </details>
    <p className="w-full text-sm text-muted-foreground">Paket belum ditandatangani. Cocokkan SHA-256 sebelum ekstraksi dan ikuti kebijakan perusahaan.</p>
    {error && <p role="alert">Paket gagal diunduh. Periksa akses perusahaan dan coba lagi.</p>}
  </div>;
}

export function AgentManagement({ notices, agents, selected, companyId, select, permissions, refresh }: Props) {
  const columns: ColumnDef<Agent>[] = [
    { accessorKey: "agent_id", header: "ID Agen", cell: ({ row }) =>
      <Button variant={selected?.agent_id === row.original.agent_id ? "default" : "outline"}
        onClick={() => select(row.original.agent_id)}>{row.original.agent_id}</Button> },
    { accessorKey: "hostname", header: "Hostname" },
    { id: "version", header: "Versi", accessorFn: a => a.agent_info?.version ?? "—" },
    { id: "upgrade", header: "Pembaruan", accessorFn: upgrade },
    { id: "delivery", header: "Pengiriman", accessorFn: delivery },
    { id: "status", header: "Koneksi", accessorFn: a => a.credential_active === false ? "Dinonaktifkan" : a.uninstalled ? "Dihapus" : a.status,
      cell: ({ getValue }) => <Badge>{getValue<string>()}</Badge> },
    { id: "service", header: "Layanan", accessorFn: a => a.uninstalled ? "Dihapus" : a.agent_info ? modes[a.agent_info.mode] : "Belum Diketahui" },
    { id: "endpoint", header: "Jalur Terakhir", accessorFn: a => role(a.endpoint_role) },
    { accessorKey: "queue_depth", header: "Antrean" },
    { accessorKey: "clock_offset_seconds", header: "Selisih Jam (Detik)", cell: ({ row }) => {
      const n = row.original.clock_offset_seconds;
      return n == null ? "—" : <span className={Math.abs(n) >= 10 ? "font-semibold text-amber-600" : ""}>{n > 0 ? "+" : ""}{n}</span>;
    } },
    { accessorKey: "last_sync_at", header: "Sinkronisasi Terakhir", cell: ({ row }) => displayTime(row.original.last_sync_at) },
  ];
  return <>
    <Card className="min-w-0 space-y-3 agent-panel">
      <h2 className="font-semibold">Daftar Agen</h2>
      <InstallerDownloads companyId={companyId} />
      <p className="text-sm text-muted-foreground">Pilih ID agen untuk melihat riwayat. Status dan antrean mengikuti laporan terakhir.
        Selisih positif berarti jam agen lebih maju. Latensi jaringan dapat memengaruhi perkiraan.</p>
      <DataTable columns={columns} data={agents} canExport={permissions.can_export} filename="agen"
        tableLabel="Daftar Agen" searchPlaceholder="Cari Agen…" />
    </Card>
    {notices}
    {selected && <AgentDetails key={selected.agent_id} agent={selected} companyId={companyId} permissions={permissions} refresh={refresh} />}
  </>;
}
