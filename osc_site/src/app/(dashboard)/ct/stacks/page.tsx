"use client";

import dynamic from "next/dynamic";
import { notFound } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { useTenant } from "@/context/TenantContext";
import HostNodeCombobox from "@/components/ct/HostNodeCombobox";
import StackStatusGrid from "@/components/ct/StackStatusGrid";
import { readStack, changeStack, readDockerHosts, offlineHostWarning } from "@/services/stacks";
import { deployBodyLimit, stackName, type DockerHost, type StackAction, type StackService } from "@/validations/stacks.schema";

const ComposeEditor = dynamic(() => import("@/components/ct/MonacoComposeEditor"), {
  ssr: false, loading: () => <p role="status">Memuat editor…</p>,
});
const labels = { deploy: "Deploy", start: "Start", restart: "Restart", stop: "Stop" };
const secondary = "min-h-11 rounded-md border px-4 font-medium disabled:opacity-50";

function StackWorkspace({ company, name, canExecute }: { company: string | null; name: string; canExecute: boolean }) {
  const [draft, setDraft] = useState({ yaml: "", error: "" });
  const update = useCallback((yaml: string, error: string) => setDraft({ yaml, error }), []);
  const [services, setServices] = useState<StackService[] | null>(null);
  const [revision, setRevision] = useState(0);
  const [error, setError] = useState("");
  const [message, setMessage] = useState("");
  const [active, setActive] = useState<StackAction | null>(null);
  const [hosts, setHosts] = useState<DockerHost[]>();
  const [hostError, setHostError] = useState(false);
  const [hostId, setHostId] = useState<string | null>(null);
  const [toast, setToast] = useState("");
  const host = hosts?.find(item => item.host_id === hostId) ?? null;
  const deployment = host && { host_id: host.host_id, stack_name: name, compose_content: draft.yaml };
  const tooLarge = deployment !== null && new TextEncoder().encode(JSON.stringify(deployment)).byteLength > deployBodyLimit;
  const blocked = !deployment || !host?.can_deploy || host.status !== "ONLINE" || hostError;
  useEffect(() => {
    if (!company || !canExecute) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function refresh(companyId: string) {
      try {
        const rows = await readDockerHosts(companyId, controller.signal);
        if (!controller.signal.aborted) {
          setHosts(rows);
          setHostError(false);
        }
      } catch {
        if (!controller.signal.aborted) setHostError(true);
      } finally {
        if (!controller.signal.aborted) timer = setTimeout(() => void refresh(companyId), 15000);
      }
    }
    void refresh(company);
    return () => { controller.abort(); clearTimeout(timer); };
  }, [company, canExecute]);
  useEffect(() => {
    const controller = new AbortController();
    setError("");
    setServices(null);
    readStack(company, name, controller.signal).then(rows => {
      if (!controller.signal.aborted) setServices(rows);
    }).catch(cause => {
      if (!controller.signal.aborted) setError(cause instanceof Error ? cause.message : "Status gagal dimuat.");
    });
    return () => controller.abort();
  }, [company, name, revision]);

  async function execute(action: StackAction) {
    if (!canExecute || active) return;
    if (action === "deploy" && (blocked || tooLarge || draft.error || !draft.yaml.trim())) {
      if (host?.status === "OFFLINE") setToast(offlineHostWarning);
      return;
    }
    const target = action === "deploy" && host ? ` ke ${host.host_name}` : "";
    if (!window.confirm(`${labels[action]} seluruh stack ${name}${target}?`)) return;
    setActive(action);
    setMessage("");
    try {
      await changeStack(company, name, action, action === "deploy" ? deployment ?? undefined : undefined);
      setMessage(`${labels[action]} selesai.`);
    } catch (cause) {
      const warning = cause instanceof Error ? cause.message : "Operasi gagal.";
      if (action === "deploy" && warning === offlineHostWarning) {
        setToast(warning);
        setHosts(rows => rows?.map(row => row.host_id === hostId ? { ...row, status: "OFFLINE", can_deploy: false } : row));
      } else setMessage(warning);
    } finally {
      setServices(null);
      setRevision(value => value + 1);
      setActive(null);
    }
  }
  return <>
    {canExecute && <form className="panel space-y-3" onSubmit={event => {
      event.preventDefault();
      void execute("deploy");
    }}>
      <h2 className="section-title">docker-compose.yml</h2>
      <div className="max-w-md">
        <HostNodeCombobox hosts={hosts ?? []} value={host} disabled={!!active || !hosts?.length}
          onChange={choice => {
            setHostId(choice?.host_id ?? null);
            setToast(choice?.status === "OFFLINE" ? offlineHostWarning : "");
          }} />
      </div>
      {hostError && <p role="status">Status target host gagal dimuat. Sistem akan mencoba lagi.</p>}
      {!hostError && !hosts && <p role="status">Memuat target host…</p>}
      {hosts?.length === 0 && !hostError && <p>Belum ada host aktif untuk perusahaan ini.</p>}
      {host && <p className="text-sm text-slate-700">{host.host_ip ?? "IP belum tercatat"} · {host.status}
        {host.status === "ONLINE" && !host.can_deploy && " · Koneksi deployment belum tersedia"}</p>}
      <p className="text-sm">Setiap layanan memerlukan image. Konfigurasi diterapkan pada stack <strong>{name}</strong>.</p>
      <ComposeEditor onChange={update} />
      {(draft.error || tooLarge) && <p role="alert" className="text-red-800">{draft.error || "Ukuran permintaan melebihi 128 KiB."}</p>}
      <button className="primary sm:w-auto" type="submit" disabled={!!active || blocked || tooLarge || !!draft.error || !draft.yaml.trim()}>
        Deploy Stack
      </button>
    </form>}
    {toast && <div role="alert" className="fixed inset-x-3 bottom-4 z-30 mx-auto flex max-w-md items-start gap-3 rounded-lg
      border border-amber-300 bg-amber-50 p-3 text-sm text-amber-950 shadow-lg">
      <p className="flex-1">{toast}</p>
      <button className="min-h-9 rounded px-2 font-medium hover:bg-amber-100" type="button"
        onClick={() => setToast("")}>Tutup</button>
    </div>}
    <section className="panel space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="section-title">Container · {name}</h2>
        <div className="flex flex-wrap gap-2">
          <button className={secondary} disabled={!!active} onClick={() => setRevision(v => v + 1)}>Muat ulang</button>
          {canExecute && (["start", "restart", "stop"] as const).map(action => <button key={action} className={secondary}
            disabled={!!active || !services?.length} onClick={() => void execute(action)}>{labels[action]}</button>)}
        </div>
      </div>
      {error ? <p role="alert">{error}</p> : services ? <StackStatusGrid services={services} /> : <p role="status">Memuat status container…</p>}
      <p role="status">{active ? `${labels[active]} sedang berjalan…` : message}</p>
    </section>
  </>;
}

export default function StacksPage() {
  const { data, busy, profileUnavailable } = useTenant();
  const [target, setTarget] = useState("");
  const [name, setName] = useState("");
  const permission = data?.profile.permissions.find(p => p.sub_module_code === "CT01" && p.can_read);
  if (busy) return <p role="status">Memuat perusahaan…</p>;
  if (!profileUnavailable && !permission) notFound();
  const company = data?.companies.find(item => item.company_id === data.scope.company_id);
  return <main className="mx-auto max-w-6xl space-y-5 p-4 sm:p-6">
    <header><h1 className="text-2xl font-semibold">Docker Stacks</h1><p>{company?.company_name ?? "Perusahaan aktif dalam sesi"}</p></header>
    <form className="panel" onSubmit={event => {
      event.preventDefault();
      if (stackName.safeParse(target).success) setName(target);
    }}>
      <label className="label" htmlFor="stack-name">Nama stack</label>
      <div className="flex flex-wrap gap-2"><input id="stack-name" className="field sm:max-w-sm" value={target}
        placeholder="misalnya web-prod" required maxLength={63} pattern="[a-z][a-z0-9\-]{0,62}"
        title="Awali dengan huruf kecil, lalu gunakan huruf kecil, angka, atau tanda hubung."
        onChange={event => setTarget(event.target.value)} />
        <button className={secondary}>Buka stack</button></div>
    </form>
    {name && <StackWorkspace key={`${data?.scope.company_id}:${name}`} company={data?.scope.company_id ?? null} name={name}
      canExecute={!!permission?.can_execute} />}
  </main>;
}
