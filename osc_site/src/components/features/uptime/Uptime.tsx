"use client";

import { useEffect, useState } from "react";
import { useTenant } from "@/context/TenantContext";
import { readUptime } from "@/services/uptime";
import type { UptimeTarget } from "@/validations/uptime.schema";
import { CertificateWarning, TargetCard } from "./TargetCard";

function CompanyUptime({ companyId }: { companyId: string }) {
  const [targets, setTargets] = useState<UptimeTarget[] | null>(null);
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const next = await readUptime(companyId, controller.signal);
        if (controller.signal.aborted) return;
        setTargets(next);
        setError("");
      } catch (cause) {
        if (controller.signal.aborted) return;
        setTargets(null);
        setError(cause instanceof Error && cause.name === "Error" ? cause.message : "Data uptime gagal dimuat.");
      }
      timer = setTimeout(poll, 60000);
    }
    void poll();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [companyId, revision]);

  return <>
    <button className="field w-auto" onClick={() => setRevision(n => n + 1)}>Muat ulang</button>
    {targets && <CertificateWarning targets={targets} />}
    {error ? <p role="alert">{error}</p> : targets === null ? <p role="status">Memuat status endpoint…</p> :
      targets.length === 0 ? <p className="panel">Belum ada target uptime untuk perusahaan ini.</p> :
      <div className="grid gap-4 lg:grid-cols-2">{targets.map(target =>
        <TargetCard key={target.target_id} target={target} />)}</div>}
  </>;
}

export function Uptime() {
  const { data, busy, error } = useTenant();
  return <main className="space-y-4 p-4 md:p-6"><h1 className="text-2xl font-semibold">Uptime &amp; SSL</h1>
    {busy ? <p role="status">Memuat perusahaan…</p> : data ?
      <CompanyUptime key={data.scope.company_id} companyId={data.scope.company_id} /> :
      <p role="alert">{error || "Perusahaan belum tersedia."}</p>}
  </main>;
}
