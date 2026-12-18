"use client";
import { Bar, BarChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import type { Metrics } from "./types";
export function UptimeBarChart({ metrics }: { metrics?: Metrics }) {
 if (!metrics?.history?.length) return <p>Belum ada riwayat pemeriksaan.</p>;
 return <div className="h-56 w-full" aria-label="Grafik latensi harian"><ResponsiveContainer width="100%" height="100%"><BarChart data={metrics.history}><XAxis dataKey="day" tick={{fontSize: 10}} /><YAxis unit=" ms" /><Tooltip /><Bar dataKey="average_response_time_ms" name="Latensi rata-rata (ms)" fill="var(--accent)" /></BarChart></ResponsiveContainer></div>;
}
export function UptimeBars({ metrics }: { metrics?: Metrics }) { return <div className="flex max-w-48 gap-0.5" aria-label="Ketersediaan harian">{metrics?.history?.length ? metrics.history.map(day => <span key={day.day} title={`${day.day}: ${day.uptime_percentage == null ? "tidak ada data" : day.uptime_percentage.toFixed(2) + "%"}`} className={`h-6 min-w-1 flex-1 rounded-sm ${day.uptime_percentage == null ? "bg-gray-300" : day.uptime_percentage >= 99 ? "bg-green-500" : day.uptime_percentage > 0 ? "bg-yellow-500" : "bg-red-500"}`} />) : "—"}</div>; }
