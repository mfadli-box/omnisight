"use client";

import { useEffect, useState } from "react";
import { Activity, Radio, RadioTower } from "lucide-react";
import { DataTable } from "@/components/ui/data-table";
import type { ColumnDef } from "@tanstack/react-table";

type Agent = { agent_id: string; hostname: string | null; status: string; last_seen_at: string | null };

const columns: ColumnDef<Agent>[] = [
  { accessorKey: "agent_id", header: "Agen" },
  { accessorKey: "hostname", header: "Host" },
  { accessorKey: "status", header: "Status" },
  { accessorKey: "last_seen_at", header: "Terakhir aktif" },
];

export function Dashboard() {
  const [agents, setAgents] = useState<Agent[]>();
  const [unavailable, setUnavailable] = useState(false);
  useEffect(() => {
    const abort = new AbortController();
    fetch("/api/proxy/telemetry/metrics", { signal: abort.signal, cache: "no-store" })
      .then(async (response) => {
        if (!response.ok) { setUnavailable(true); return; }
        const result = await response.json();
        setAgents(result.agents);
      })
      .catch(() => { if (!abort.signal.aborted) setUnavailable(true); });
    return () => abort.abort();
  }, []);

  const online = agents?.filter((agent) => agent.status === "ONLINE").length;
  const cards = [
    { label: "Agen terdaftar", value: agents?.length, icon: RadioTower },
    { label: "Agen online", value: online, icon: Activity },
    { label: "Agen offline", value: agents && online !== undefined ? agents.length - online : undefined, icon: Radio },
  ];
  return <>
    <div className="page-heading"><div><h1>Ringkasan</h1><p>Status agen pada perusahaan yang dipilih.</p></div></div>
    {unavailable ? <p role="status">Telemetri tidak tersedia untuk ruang kerja ini.</p> : <>
      <div className="cards">
        {cards.map(({ label, value, icon: Icon }) => <div className="metric-card" key={label}>
          <div className="metric-top"><span>{label}</span><Icon size={18} /></div>
          <strong>{value ?? "…"}</strong>
        </div>)}
      </div>
      <section className="table-card"><h2>Agen</h2>
        <DataTable columns={columns} data={agents ?? []} loading={!agents} filename="agen" canExport={false} />
      </section>
    </>}
  </>;
}
