"use client";

import { useEffect, useState } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { DataTable } from "@/components/ui/data-table";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { FieldError } from "@/components/ui/field";
import { apiClient, ApiError } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import { AlertForm } from "./AlertForm";
import { listAlerts, listMonitors, metrics, operators, type AlertRule } from "./alert-api";

type Agent = { agent_id: string; hostname: string | null };

async function snapshot(company: string, signal: AbortSignal) {
  const request = { headers: { "X-Company-ID": company }, signal };
  const [rules, incidents, channels, monitors, telemetry, permissions] = await Promise.all([
    listAlerts("alert-rules", request), listAlerts("incidents", request),
    listAlerts("notification-channels", request),
    listMonitors(request).catch(() => null),
    apiClient<{ agents: Agent[] }>("telemetry/metrics", request).catch(() => null),
    apiClient<{ can_create: boolean; can_update: boolean; can_export: boolean }>("monitoring/alert-options", request),
  ]);
  return {
    permissions,
    rules, incidents, channels,
    monitors: monitors?.map(item => ({ id: item.monitor_id, name: item.name })),
    agents: telemetry?.agents.map(agent => ({
      id: agent.agent_id, name: agent.hostname ? `${agent.hostname} · ${agent.agent_id}` : agent.agent_id,
    })),
  };
}

type Snapshot = Awaited<ReturnType<typeof snapshot>>;
const date = (iso: string | null) => iso ? new Date(iso).toLocaleString("id-ID") : "—";
const state = (active: boolean) => active ? "Aktif" : "Nonaktif";

type Activation = {
  path: "alert-rules" | "notification-channels"; id: string; active: boolean; name: string;
};

function channelName(channel: { type: string; channel_id: string }) {
  return `${channel.type} · ${channel.channel_id.slice(0, 8)}`;
}

function Alerts({ company }: { company: string }) {
  const [data, setData] = useState<Snapshot>();
  const [revision, setRevision] = useState(0);
  const [dialog, setDialog] = useState<"rule" | "channel">();
  const [activation, setActivation] = useState<Activation>();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState(false);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const reload = () => setRevision(previous => previous + 1);

  useEffect(() => {
    const controller = new AbortController();
    const { signal } = controller;
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const result = await snapshot(company, signal);
        if (!signal.aborted) {
          setData(result);
          setFailure(false);
        }
      } catch {
        if (!signal.aborted) {
          setData(undefined);
          setFailure(true);
        }
      } finally {
        if (!signal.aborted) timer = setTimeout(refresh, 30000);
      }
    }
    void refresh();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [company, revision]);

  async function acknowledge(id: string) {
    setPending(true);
    setError("");
    setNotice("");
    try {
      await apiClient(`monitoring/incidents/${id}/acknowledge`, {
        method: "POST", headers: { "X-Company-ID": company },
      });
      setNotice("Insiden dikonfirmasi. Pemulihan tetap mengikuti hasil pemeriksaan.");
      reload();
    } catch { setError("Konfirmasi gagal. Periksa izin dan status insiden."); }
    finally { setPending(false); }
  }

  function activationButton(item: Activation) {
    if (!data?.permissions.can_update) return "—";
    return <Button variant="outline" disabled={pending} onClick={() => {
      setError("");
      setNotice("");
      setActivation(item);
    }}>{item.active ? "Aktifkan" : "Nonaktifkan"}</Button>;
  }

  async function changeStatus(item: Activation) {
    setPending(true);
    try {
      await apiClient(`monitoring/${item.path}/${item.id}/activation`, {
        method: "PUT", headers: { "Content-Type": "application/json", "X-Company-ID": company },
        body: JSON.stringify({ is_active: item.active }),
      });
      setNotice(item.active ? "Status diubah menjadi aktif." : "Status diubah menjadi nonaktif.");
    } catch (cause) {
      setError(cause instanceof ApiError && cause.code === "open_incident"
        ? "Aturan masih memiliki insiden terbuka. Tunggu pemulihan sebelum menonaktifkan aturan."
        : "Status gagal diubah. Periksa izin dan coba lagi.");
    } finally {
      setPending(false);
      setActivation(undefined);
      reload();
    }
  }

  const monitorNames = new Map(data?.monitors?.map(option => [option.id, option.name]));
  const agentNames = new Map(data?.agents?.map(option => [option.id, option.name]));
  const ruleNames = new Map<string, string>();
  function describe(rule: AlertRule) {
    const target = rule.monitor_id ? monitorNames.get(rule.monitor_id) ?? "Monitor tidak tersedia"
      : agentNames.get(rule.agent_id ?? "") ?? rule.agent_id ?? "Agen tidak tersedia";
    const condition = rule.metric_type === "is_up" && rule.condition === "eq" && rule.threshold_value === 0
      ? "DOWN" : `${metrics[rule.metric_type]} ${operators[rule.condition]} ${rule.threshold_value}`;
    ruleNames.set(rule.rule_id, `${target} · ${condition} · ${rule.duration_sec} dtk`);
    return { ...rule, target, conditionText: condition };
  }
  const rules = data?.rules.map(describe) ?? [];
  return <main className="studio-dashboard">
    <header className="studio-section-heading studio-dashboard-heading">
      <div><h1>Peringatan dan Insiden</h1><p>Diperbarui setiap 30 detik untuk perusahaan aktif</p></div>
      <Button variant="outline" onClick={reload}>Muat ulang</Button>
    </header>
    <FieldError>{failure ? "Data MS03 tidak tersedia. Periksa izin perusahaan dan coba lagi." : error}</FieldError>
    {notice && <p role="status">{notice}</p>}
    {!data && !failure && <p role="status">Memuat peringatan…</p>}
    {data && <>
      <Card className="studio-section">
        <div className="studio-section-heading">
          <h2>Insiden</h2>
          <Badge>{data.incidents.filter(item => item.status !== "RESOLVED").length} aktif</Badge>
        </div>
        <DataTable data={data.incidents} tableLabel="Insiden" filename="insiden" canExport={data.permissions.can_export}
          emptyMessage="Belum ada insiden." columns={[
            { id: "rule", header: "Sumber dan kondisi", accessorFn: item => ruleNames.get(item.rule_id) ?? "Aturan tidak tersedia" },
            { accessorKey: "status", header: "Status", cell: ({ row }) => <Badge>{row.original.status}</Badge> },
            { accessorKey: "triggered_at", header: "Mulai", cell: ({ row }) => date(row.original.triggered_at) },
            { accessorKey: "acknowledged_at", header: "Dikonfirmasi", cell: ({ row }) => date(row.original.acknowledged_at) },
            { accessorKey: "resolved_at", header: "Pulih", cell: ({ row }) => date(row.original.resolved_at) },
            { id: "action", header: "Tindakan", cell: ({ row }) => data.permissions.can_update && row.original.status === "TRIGGERED"
              ? <Button variant="outline" disabled={pending} onClick={() => acknowledge(row.original.incident_id)}>Konfirmasi</Button> : "—" },
          ]} />
      </Card>
      <Card className="studio-section">
        <div className="studio-section-heading">
          <h2>Aturan peringatan</h2>
          {data.permissions.can_create && <Button onClick={() => setDialog("rule")}>Tambah aturan</Button>}
        </div>
        {!data.monitors && <p>Daftar monitor tidak tersedia. Periksa akses Uptime.</p>}
        {!data.agents && <p>Daftar agen tidak tersedia. Periksa akses Telemetri.</p>}
        <DataTable data={rules} tableLabel="Aturan peringatan" filename="aturan" canExport={data.permissions.can_export}
          emptyMessage="Belum ada aturan." columns={[
            { accessorKey: "target", header: "Sumber" },
            { accessorKey: "conditionText", header: "Kondisi" },
            { accessorKey: "duration_sec", header: "Durasi (detik)" },
            { id: "active", header: "Status", accessorFn: rule => state(rule.is_active) },
            { id: "action", header: "Tindakan", cell: ({ row }) => activationButton({
              path: "alert-rules", id: row.original.rule_id, active: !row.original.is_active,
              name: ruleNames.get(row.original.rule_id) ?? row.original.target,
            }) },
          ]} />
      </Card>
      <Card className="studio-section">
        <div className="studio-section-heading">
          <h2>Kanal notifikasi</h2>
          {data.permissions.can_create && <Button onClick={() => setDialog("channel")}>Tambah webhook</Button>}
        </div>
        <DataTable data={data.channels} tableLabel="Kanal notifikasi" filename="kanal" canExport={data.permissions.can_export}
          emptyMessage="Belum ada kanal." columns={[
            { id: "channel", header: "Kanal", accessorFn: channelName },
            { id: "active", header: "Status", accessorFn: item => state(item.is_active) },
            { id: "action", header: "Tindakan", cell: ({ row }) => activationButton({
              path: "notification-channels", id: row.original.channel_id, active: !row.original.is_active,
              name: channelName(row.original),
            }) },
          ]} />
      </Card>
      {activation && data.permissions.can_update && <Dialog open onOpenChange={open => {
        if (!open && !pending) setActivation(undefined);
      }}>
        <DialogContent className="space-y-4">
          <DialogTitle>{activation.active ? "Aktifkan" : "Nonaktifkan"} {activation.path === "alert-rules" ? "aturan" : "kanal"}?</DialogTitle>
          <DialogDescription className="break-words">{activation.name}</DialogDescription>
          <p>{activation.path === "alert-rules"
            ? "Riwayat insiden tetap tersedia. Saat aturan diaktifkan, perhitungan durasi dimulai kembali."
            : activation.active ? "Kanal ini akan menerima notifikasi baru untuk perusahaan aktif."
            : "Notifikasi yang masih mengantre akan dibatalkan. Pengiriman yang sedang berjalan mungkin tetap sampai."}</p>
          <div className="flex justify-end gap-2">
            <DialogClose asChild><Button disabled={pending} variant="outline">Batal</Button></DialogClose>
            <Button variant={activation.active ? "default" : "destructive"} disabled={pending}
              onClick={() => changeStatus(activation)}>Terapkan</Button>
          </div>
        </DialogContent>
      </Dialog>}
      {dialog && data.permissions.can_create && <AlertForm company={company} monitors={data.monitors ?? []} agents={data.agents ?? []}
        channel={dialog === "channel"} close={() => setDialog(undefined)} saved={() => {
          setError("");
          setNotice(dialog === "channel" ? "Webhook diaktifkan." : "Aturan disimpan.");
          setDialog(undefined);
          reload();
        }} />}
    </>}
  </main>;
}

export default function AlertsPage() {
  const company = useCompanyStore(store => store.currentCompanyId);
  return company ? <Alerts key={company} company={company} /> : <p>Pilih perusahaan.</p>;
}
