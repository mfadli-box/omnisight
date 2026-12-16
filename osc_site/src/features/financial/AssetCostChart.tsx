"use client";
import { Bar, BarChart, CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { Summary } from "./types";

export type TrendPoint = { month: string; book: number };
export function AssetCostChart({ summary, trend, areas, currency }: { summary: Summary | null; trend: TrendPoint[]; areas: Record<string, string>; currency: string }) {
  const allocations = summary?.by_area_category.filter(a => a.currency === currency) ?? [];
  const category = new Map<string, number>();
  const area = new Map<string, number>();
  for (const row of allocations) {
    const amount = Number(row.total_cost);
    category.set(row.category, (category.get(row.category) ?? 0) + amount);
    const name = row.area_id ? areas[row.area_id] ?? "Area tidak tersedia" : "Tanpa area";
    area.set(name, (area.get(name) ?? 0) + amount);
  }
  const sections = [
    { title: "Alokasi per kategori", data: Array.from(category, ([name, value]) => ({ name, value })) },
    { title: "Alokasi per area", data: Array.from(area, ([name, value]) => ({ name, value })) },
  ];
  return <div className="grid gap-4 xl:grid-cols-2">{sections.map(section => <section key={section.title} className="rounded-xl border p-5"><h2 className="font-semibold">{section.title}</h2>{section.data.length ? <div className="mt-4 h-64"><ResponsiveContainer width="100%" height="100%"><BarChart data={section.data} margin={{bottom: 25}}><CartesianGrid strokeDasharray="3 3"/><XAxis dataKey="name" tick={{fontSize: 10}} interval={0}/><YAxis/><Tooltip formatter={v => `${currency} ${Number(v).toLocaleString("id-ID", {maximumFractionDigits: 4})}`}/><Bar dataKey="value" name="Total biaya" fill="#2563eb"/></BarChart></ResponsiveContainer></div> : <p className="mt-4 text-sm">Belum ada data untuk periode ini.</p>}</section>)}<section className="rounded-xl border p-5 xl:col-span-2"><h2 className="font-semibold">Nilai buku aset · 12 bulan terakhir</h2><div className="mt-4 h-64"><ResponsiveContainer width="100%" height="100%"><LineChart data={trend}><CartesianGrid strokeDasharray="3 3"/><XAxis dataKey="month" tick={{fontSize: 10}}/><YAxis/><Tooltip formatter={v => `${currency} ${Number(v).toLocaleString("id-ID", {maximumFractionDigits: 4})}`}/><Line type="monotone" dataKey="book" name="Nilai buku" stroke="#059669" strokeWidth={2}/></LineChart></ResponsiveContainer></div></section></div>;
}
