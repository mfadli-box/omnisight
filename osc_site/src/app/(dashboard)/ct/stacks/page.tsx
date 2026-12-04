"use client";

import dynamic from "next/dynamic";
import { notFound } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { useTenant } from "@/context/TenantContext";
import StackStatusGrid from "@/components/ct/StackStatusGrid";
import { readStack, changeStack } from "@/services/stacks";
import { stackName, type StackAction, type StackService } from "@/validations/stacks.schema";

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
    if (!canExecute || active || !window.confirm(`${labels[action]} seluruh stack ${name}?`)) return;
    setActive(action);
    setMessage("");
    try {
      await changeStack(company, name, action, draft.yaml);
      setMessage(`${labels[action]} selesai.`);
    } catch (cause) {
      setMessage(cause instanceof Error ? cause.message : "Operasi gagal.");
    } finally {
      setServices(null);
      setRevision(value => value + 1);
      setActive(null);
    }
  }
  return <>
    {canExecute && <section className="panel space-y-3">
      <h2 className="section-title">docker-compose.yml</h2>
      <p className="text-sm">Tulis atau tempel konfigurasi untuk deploy ke <strong>{name}</strong>. Setiap layanan memerlukan image.</p>
      <ComposeEditor onChange={update} />
      {draft.error && <p role="alert" className="text-red-800">{draft.error}</p>}
      <button className="primary sm:w-auto" disabled={!!active || !!draft.error || !draft.yaml.trim()}
        onClick={() => void execute("deploy")}>Deploy</button>
    </section>}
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
