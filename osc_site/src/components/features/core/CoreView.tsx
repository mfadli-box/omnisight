"use client";

import dynamic from "next/dynamic";
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { useTenant } from "@/context/TenantContext";
import { tenantFetch } from "@/services/tenant";
import { coreResources, pamInput } from "@/validations/core.schema";

const BastionTerminalModal = dynamic(() => import("@/components/se/BastionTerminalModal"), { ssr: false });
type Selection = { credentialId: string; title: string; protocol: "SSH" | "RDP" };

const views = {
  pam: { title: "Vault PAM", columns: ["Nama", "Protokol", "Host", "Pengguna", "Kredensial", "Terminal"] },
  threats: { title: "Insiden keamanan", columns: ["Waktu", "Jenis", "Tingkat", "Alamat sumber", "Rute", "Tindakan"] },
  agents: { title: "Metrik Agent", columns: ["Server", "Status", "CPU", "RAM", "Disk"] },
};

const safe = (value: string) => value.replace(/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/gi, "[referensi]");
const percent = (value: number | null) => value === null ? "—" : new Intl.NumberFormat("id-ID", {
  style: "percent", maximumFractionDigits: 1,
}).format(value / 100);

function tableRows(resource: keyof typeof views, value: unknown, openSession?: (selection: Selection) => void): ReactNode[][] {
  if (resource === "pam") return coreResources.pam.schema.parse(value).map(entry => [
    safe(entry.title), entry.protocol, entry.host + " (" + entry.port + ")", safe(entry.username),
    [entry.has_password ? "Kata sandi" : "", entry.has_private_key ? "Kunci privat" : ""].filter(Boolean).join(", ") || "—",
    openSession ? <button type="button" className="field whitespace-nowrap" onClick={() => openSession({
      credentialId: entry.credential_id, title: safe(entry.title), protocol: entry.protocol,
    })}>Connect {entry.protocol}</button> : "—",
  ]);
  if (resource === "threats") return coreResources.threats.schema.parse(value).map(event => [
    new Date(event.timestamp).toLocaleString("id-ID"), event.event_type, event.severity,
    event.source_ip, event.route ? safe(event.route) : "—", event.action,
  ]);
  return coreResources.agents.schema.parse(value).map(agent => [
    safe(agent.host), agent.online === null ? "Belum melapor" : agent.online ? "Aktif" : "Tidak terhubung",
    percent(agent.cpu), percent(agent.ram), percent(agent.disk),
  ]);
}

export function CoreView({ resource }: { resource: keyof typeof views }) {
  const { data } = useTenant();
  const scope = data?.scope ?? null;
  const [session, setSession] = useState<Selection | null>(null);
  const [revision, refresh] = useState(0);
  const [rows, setRows] = useState<ReactNode[][] | null>(null);
  const [error, setError] = useState("");
  const [feedback, setFeedback] = useState("");
  const [saving, setSaving] = useState(false);
  const [isRdp, setRdp] = useState(false);
  const [showForm, setShowForm] = useState(false);
  const permission = data?.profile.permissions.find(item => item.sub_module_code === "SE01");
  const canExecute = permission?.can_execute ?? false;
  const view = views[resource];

  useEffect(() => {
    const request = new AbortController();
    setError("");
    tenantFetch("/api/proxy/core/" + resource, scope, { signal: request.signal })
      .then(async response => {
        if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk melihat data ini.");
        if (!response.ok) throw new Error("Layanan belum tersedia.");
        const result = tableRows(resource, await response.json(), canExecute ? setSession : undefined);
        if (!request.signal.aborted) setRows(result);
      })
      .catch(reason => {
        if (!request.signal.aborted) setError(reason instanceof Error ? reason.message : "Data gagal dimuat.");
      });
    return () => request.abort();
  }, [resource, revision, scope, canExecute]);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const fields = new FormData(form);
    const keyFile = fields.get("private_key");
    if (keyFile instanceof File && keyFile.size > 16384) {
      setFeedback("Berkas kunci privat maksimal 16 KiB.");
      return;
    }
    const privateKey = keyFile instanceof File && keyFile.size ? await keyFile.text().catch(() => null) : undefined;
    if (privateKey === null) {
      setFeedback("Berkas kunci privat tidak dapat dibaca.");
      return;
    }
    const parsed = pamInput.safeParse({
      title: fields.get("title"), protocol: fields.get("protocol"), host: fields.get("host"),
      port: Number(fields.get("port")), username: fields.get("username"),
      password: fields.get("password") || undefined, private_key: privateKey,
    });
    setFeedback("");
    if (!parsed.success) {
      setFeedback("Periksa alamat IP, port, dan kredensial sebelum menyimpan.");
      return;
    }
    setSaving(true);
    try {
      const response = await tenantFetch("/api/proxy/core/pam", scope, {
        method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(parsed.data),
      });
      if (response.status === 403) throw new Error("Anda tidak memiliki izin untuk menyimpan kredensial.");
      if (!response.ok) throw new Error("Kredensial gagal disimpan.");
      form.reset();
      setRdp(false);
      setShowForm(false);
      setFeedback("Kredensial tersimpan.");
      refresh(n => n + 1);
    } catch (cause) {
      setFeedback(cause instanceof Error ? cause.message : "Kredensial gagal disimpan.");
    } finally {
      setSaving(false);
    }
  }

  return <main className="space-y-4 p-4 md:p-6">
    <header className="flex flex-wrap items-center justify-between gap-3">
      <h1 className="text-2xl font-semibold">{view.title}</h1>
      <div className="flex gap-3">
        <button className="field" onClick={() => refresh(n => n + 1)}>Muat ulang</button>
        {resource === "pam" && permission?.can_create && !error && <button className="primary" onClick={() => { setRdp(false); setShowForm(open => !open); }}>
          {showForm ? "Tutup formulir" : "Tambah kredensial"}
        </button>}
      </div>
    </header>
    {feedback && <p role="status">{feedback}</p>}
    {resource === "pam" && showForm && <form className="panel grid gap-4 sm:grid-cols-2" onSubmit={save}>
      <label>Nama <input className="field" name="title" required maxLength={100} /></label>
      <label>Protokol <select className="field" name="protocol" onChange={event => setRdp(event.target.value === "RDP")}>
        <option>SSH</option><option>RDP</option>
      </select></label>
      <label>Alamat IP <input className="field" name="host" required /></label>
      <label>Port <input key={String(isRdp)} className="field" name="port" type="number" defaultValue={isRdp ? 3389 : 22} min={1} max={65535} required /></label>
      <label>Nama pengguna <input className="field" name="username" required maxLength={50} /></label>
      <label>Kata sandi <input className="field" name="password" type="password" autoComplete="new-password" required={isRdp} /></label>
      {!isRdp && <label>Berkas kunci privat <input className="field" name="private_key" type="file" /></label>}
      <div className="sm:col-span-2"><button className="primary" disabled={saving}>{saving ? "Menyimpan…" : "Simpan"}</button></div>
    </form>}
    {error ? <p role="alert">{error}</p> : rows === null ? <p role="status">Memuat data…</p> : rows.length === 0 ?
      <p className="panel">Belum ada data.</p> : <div className="panel overflow-x-auto">
        <table className="w-full text-left text-sm">
          <thead><tr>{view.columns.map(column => <th className="px-3 py-2" scope="col" key={column}>{column}</th>)}</tr></thead>
          <tbody>{rows.map((row, index) => <tr className="border-t border-slate-200" key={index}>
            {row.map((cell, column) => <td className="px-3 py-3" key={column}>{cell}</td>)}
          </tr>)}</tbody>
        </table>
      </div>}
    {session && scope && <BastionTerminalModal {...session} company={scope.company_id} onClose={() => setSession(null)} />}
  </main>;
}
