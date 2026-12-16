"use client";
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { DailySummary, MonthlySummary } from "./types";

export function SummaryMetricsPanel({daily,monthly}:{daily:DailySummary[];monthly:MonthlySummary[]}) {
  const latest=daily.at(-1);
  const month=monthly.at(-1);
  const chart=daily.map(row=>({date:row.summary_date.slice(5),uptime:row.uptime_percentage,opened:row.total_tickets_opened,resolved:row.total_tickets_resolved,security:row.total_security_events}));
  return <div className="space-y-5">
    <p className="text-sm text-slate-500">Ringkasan 30 hari terakhir hingga kemarin UTC. Nilai biaya dalam IDR.</p>
    <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
      {[["Uptime terakhir",latest?.uptime_percentage == null?"—":`${latest.uptime_percentage.toFixed(2)}%`],["Tiket dibuka",daily.reduce((sum,row)=>sum+row.total_tickets_opened,0).toLocaleString("id-ID")],["Sewa Digisign bulan terakhir",month?new Intl.NumberFormat("id-ID",{style:"currency",currency:"IDR",maximumFractionDigits:2}).format(Number(month.digisign_rental_cost)):"—"],["Kejadian keamanan",daily.reduce((sum,row)=>sum+row.total_security_events,0).toLocaleString("id-ID")]].map(([name,value])=><div key={name} className="rounded-xl border p-5"><p className="text-sm text-slate-500">{name}</p><p className="mt-2 text-2xl font-semibold">{value}</p></div>)}
    </div>
    {!daily.length ? <p className="rounded-xl border p-6 text-slate-500">Ringkasan harian belum tersedia.</p> : <div className="grid gap-4 xl:grid-cols-2">
      <section className="rounded-xl border p-5"><h2 className="font-semibold">Tren uptime harian</h2><div className="mt-4 h-64"><ResponsiveContainer width="100%" height="100%"><LineChart data={chart}><CartesianGrid strokeDasharray="3 3"/><XAxis dataKey="date" fontSize={11}/><YAxis domain={[0,100]} unit="%" fontSize={11}/><Tooltip/><Line type="monotone" dataKey="uptime" name="Uptime %" stroke="#2563eb" connectNulls={false}/></LineChart></ResponsiveContainer></div></section>
      <section className="rounded-xl border p-5"><h2 className="font-semibold">Tiket dan kejadian keamanan</h2><div className="mt-4 h-64"><ResponsiveContainer width="100%" height="100%"><LineChart data={chart}><CartesianGrid strokeDasharray="3 3"/><XAxis dataKey="date" fontSize={11}/><YAxis allowDecimals={false} fontSize={11}/><Tooltip/><Line type="monotone" dataKey="opened" name="Tiket dibuka" stroke="#2563eb"/><Line type="monotone" dataKey="resolved" name="Tiket selesai" stroke="#059669"/><Line type="monotone" dataKey="security" name="Kejadian keamanan" stroke="#dc2626"/></LineChart></ResponsiveContainer></div></section>
    </div>}
    <section className="rounded-xl border p-5"><h2 className="font-semibold">Ringkasan bulanan</h2>{!monthly.length?<p className="mt-3 text-sm text-slate-500">Ringkasan bulanan belum tersedia.</p>:<div className="mt-3 grid gap-3 sm:grid-cols-2 xl:grid-cols-3">{monthly.map(row=><div className="rounded-lg bg-slate-50 p-4 dark:bg-slate-800" key={`${row.summary_year}-${row.summary_month}`}><p className="font-medium">{row.summary_year}-{String(row.summary_month).padStart(2,"0")}</p><p className="mt-2 text-sm">Sewa IDR {row.digisign_rental_cost}</p><p className="text-sm">Penyusutan IDR {row.total_depreciated_cost}</p><p className="text-sm">SLA {row.sla_compliance_rate==null?"—":`${row.sla_compliance_rate.toFixed(2)}%`}</p></div>)}</div>}</section>
  </div>;
}
