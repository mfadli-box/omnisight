"use client";

import { useEffect, useMemo, useState } from "react";
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import { createColumnHelper, flexRender, getCoreRowModel, useReactTable } from "@tanstack/react-table";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { useTenant } from "@/context/TenantContext";
import { readAgentMetrics } from "@/services/agent-metrics";
import type { AgentMetric } from "@/validations/core.schema";

type Snapshot = { time: number; agents: AgentMetric[] };
type Metric = "cpu" | "ram" | "disk_read_bytes_per_second" | "disk_write_bytes_per_second" |
  "network_rx_bytes_per_second" | "network_tx_bytes_per_second";
type Point = Partial<AgentMetric> & { time: number };
const displayHost = (host: string) => host.replace(/[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}/gi, "[referensi]");
const number = new Intl.NumberFormat("id-ID", { maximumFractionDigits: 1 });
const percent = (n: number | null) => n === null ? "—" : number.format(n) + "%";
const clock = (time: number) => new Date(time).toLocaleTimeString("id-ID");
const column = createColumnHelper<AgentMetric>();
const columns = [
  column.accessor("host", { header: "Server", cell: cell => displayHost(cell.getValue()) }),
  column.display({ id: "status", header: "Status", cell: ({ row: { original: agent } }) =>
    agent.status ?? (agent.online === null ? "Belum melapor" : agent.online ? "ONLINE" : "OFFLINE") }),
  ...(["cpu", "ram", "disk"] as const).map(key => column.accessor(key, {
    header: key === "disk" ? "Disk terpakai" : key.toUpperCase(), cell: cell => percent(cell.getValue()),
  })),
];

function Trend({ title, points, series, unit }: {
  title: string; points: Point[]; series: [Metric, string][]; unit: "%" | "B/s";
}) {
  const available = points.some(point => series.some(([key]) => point[key] != null));
  return <section className="panel min-w-0 space-y-3">
    <h3 className="font-semibold">{title} ({unit})</h3>
    {available ? <>
      <div className="flex gap-4 text-sm">{series.map(([, label], i) =>
        <span key={label} className={i ? "text-blue-600" : "text-teal-600"}>{label}</span>)}</div>
      <ResponsiveContainer width="100%" height={176}>
        <LineChart data={points} margin={{ right: 16 }}>
          <CartesianGrid strokeDasharray="3 3" vertical={false} />
          <XAxis dataKey="time" type="number" domain={["dataMin", "dataMax"]} tickFormatter={clock} minTickGap={40} />
          <YAxis width={56} domain={unit === "%" ? [0, 100] : [0, "auto"]} tickFormatter={n => number.format(n)} />
          <Tooltip labelFormatter={n => clock(Number(n))} />
          {series.map(([key, label], i) => <Line key={key} dataKey={key} name={label} unit={unit}
            stroke={i ? "#2563eb" : "#0d9488"} strokeWidth={2} dot={{ r: 2 }} isAnimationActive={false} />)}
        </LineChart>
      </ResponsiveContainer>
    </> : <p className="text-sm">Belum ada sampel {title.toLowerCase()}.</p>}
  </section>;
}

function CompanyMetrics({ companyId }: { companyId: string }) {
  const [history, setHistory] = useState<Snapshot[]>([]);
  const [error, setError] = useState("");
  const [revision, refresh] = useState(0);
  const [host, setHost] = useState("");
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      try {
        const agents = await readAgentMetrics(companyId, controller.signal);
        if (controller.signal.aborted) return;
        const snapshot = { time: Date.now(), agents };
        setHistory(previous => [...previous.slice(-59), snapshot]);
        setError("");
      } catch (cause) {
        if (controller.signal.aborted) return;
        setHistory([]);
        setError(cause instanceof Error && !(cause instanceof TypeError) && cause.name === "Error"
          ? cause.message : "Metrik agen gagal dimuat.");
      }
      timer = setTimeout(poll, 10000);
    }
    void poll();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [companyId, revision]);

  const latest = history.at(-1);
  const agents = useMemo(() => latest?.agents ?? [], [latest]);
  const table = useReactTable({ data: agents, columns, getCoreRowModel: getCoreRowModel() });
  const options = agents.map(agent => ({ id: agent.server_id, label: displayHost(agent.host) }));
  const selected = options.find(option => option.id === host) ?? options[0];
  const points = history.map(snapshot => {
    const agent = snapshot.agents.find(item => item.server_id === selected?.id);
    return { time: agent?.sample_at ? Date.parse(agent.sample_at) : snapshot.time, ...(agent?.online && agent.status !== "OFFLINE" ? agent : {}) };
  }).filter((point, index, samples) => index === samples.length - 1 || point.time !== samples[index + 1].time);
  const current = points.at(-1);

  return <>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <p className="text-sm">{latest ? "Pembaruan terakhir " + clock(latest.time) : "Pembaruan otomatis setiap 10 detik"}</p>
      <button className="field w-auto" onClick={() => refresh(value => value + 1)}>Muat ulang</button>
    </div>
    {error ? <p role="alert">{error}</p> : !latest ? <p role="status">Memuat metrik agen…</p> :
      !agents.length ? <p className="panel">Belum ada agen terdaftar untuk perusahaan ini.</p> : <>
        <div className="max-w-sm"><SearchableCombobox label="Server" options={options} value={selected}
          onChange={option => setHost(option?.id ?? "")} /></div>
        <div className="grid gap-3 sm:grid-cols-2">{(["cpu", "ram"] as const).map(key =>
          <div className="panel" key={key}><h2>{key.toUpperCase()}</h2>
            <strong className="block text-2xl">{percent(current?.[key] ?? null)}</strong>
            {current?.[key] != null && <meter aria-label={key.toUpperCase()} className="w-full"
              min={0} max={100} value={current[key]} />}
          </div>)}</div>
        <div className="grid gap-3 lg:grid-cols-2">
          <Trend title="Beban server" points={points} series={[["cpu", "CPU"], ["ram", "RAM"]]} unit="%" />
          <Trend title="I/O disk" points={points} series={[["disk_read_bytes_per_second", "Baca"], ["disk_write_bytes_per_second", "Tulis"]]} unit="B/s" />
          <Trend title="Throughput jaringan" points={points} series={[["network_rx_bytes_per_second", "Terima"], ["network_tx_bytes_per_second", "Kirim"]]} unit="B/s" />
        </div>
        <section className="panel overflow-x-auto"><h2 className="mb-2 font-semibold">Status agen osc_auto</h2>
          <table className="w-full text-left text-sm"><thead>{table.getHeaderGroups().map(group =>
            <tr key={group.id}>{group.headers.map(header => <th scope="col" key={header.id} className="p-2">
              {flexRender(header.column.columnDef.header, header.getContext())}</th>)}</tr>)}</thead>
            <tbody>{table.getRowModel().rows.map(row => <tr key={row.id} className="border-t">
              {row.getVisibleCells().map(cell => <td key={cell.id} className="p-2">
                {flexRender(cell.column.columnDef.cell, cell.getContext())}</td>)}</tr>)}</tbody>
          </table></section>
      </>}
  </>;
}

export function AgentMetrics() {
  const { data, busy, error } = useTenant();
  return <main className="space-y-4 p-4 md:p-6"><h1 className="text-2xl font-semibold">Metrik agen</h1>
    {busy ? <p role="status">Memuat perusahaan…</p> : data ? <CompanyMetrics key={data.scope.company_id}
      companyId={data.scope.company_id} /> : <p role="alert">{error || "Perusahaan belum tersedia."}</p>}
  </main>;
}
