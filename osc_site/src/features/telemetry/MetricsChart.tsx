"use client";

import { useId } from "react";
import { Activity, ArrowDownUp, HardDrive, MemoryStick, type LucideIcon } from "lucide-react";
import { Area, AreaChart, CartesianGrid, ResponsiveContainer, Tooltip, XAxis, YAxis } from "recharts";
import { Card } from "@/components/ui/card";
import type { TelemetryData } from "./telemetry-types";

const memoryUnits = [[1000 ** 3, "GB"], [1000 ** 2, "MB"]] as const;
const networkUnits = [[1000 ** 2, "MB/dtk"], [1000, "KB/dtk"]] as const;
const time = new Intl.DateTimeFormat("id-ID", { hour: "2-digit", minute: "2-digit", second: "2-digit" });
const number = new Intl.NumberFormat("id-ID", { maximumFractionDigits: 1 });
type Sample = TelemetryData["samples"][number];
type Point = {
  time: number;
  cpu: number;
  memory: number;
  disk: number | null;
  sent: number | null;
  received: number | null;
};

function networkRate(current: Sample, previous: Sample | undefined, field: "bytes_sent" | "bytes_received") {
  if (!previous) return null;
  const seconds = (Date.parse(current.received_at) - Date.parse(previous.received_at)) / 1000;
  if (seconds <= 0) return null;
  const counters = new Map(previous.metrics.interfaces.map((item) => [item.name, item]));
  const deltas = current.metrics.interfaces.flatMap((item) => {
    const before = counters.get(item.name)?.[field];
    const after = item[field];
    return !item.loopback && before != null && after != null && after >= before ? [after - before] : [];
  });
  return deltas.length ? deltas.reduce((total, delta) => total + delta, 0) / seconds : null;
}

export function chartPoints(samples: Sample[]): Point[] {
  return samples.map(({ metrics, received_at }, index) => ({
    time: Date.parse(received_at),
    cpu: metrics.cpu_percent,
    memory: metrics.memory_used_bytes,
    disk: metrics.disk_total_bytes > 0 ? 100 * metrics.disk_used_bytes / metrics.disk_total_bytes : null,
    sent: networkRate(samples[index], samples[index - 1], "bytes_sent"),
    received: networkRate(samples[index], samples[index - 1], "bytes_received"),
  }));
}

export function formatMemory(value: number) {
  const [factor, unit] = memoryUnits.find(([factor]) => value >= factor) ?? memoryUnits[1];
  return `${number.format(value / factor)} ${unit}`;
}

export const metricCharts = {
  cpu: { title: "Penggunaan CPU", icon: Activity, series: [{ key: "cpu", name: "CPU", color: "#099c85" }] },
  memory: { title: "Penggunaan Memori", icon: MemoryStick, series: [{ key: "memory", name: "RAM terpakai", color: "#6989e9" }] },
  disk: { title: "Ruang Disk Terpakai", icon: HardDrive, series: [{ key: "disk", name: "Disk", color: "#d78938" }] },
  network: { title: "Arus Jaringan", icon: ArrowDownUp, series: [
    { key: "received", name: "Unduh", color: "#099c85" },
    { key: "sent", name: "Unggah", color: "#6989e9" },
  ] },
} satisfies Record<string, { title: string; icon: LucideIcon; series: { key: keyof Point; name: string; color: string }[] }>;

export type Metric = keyof typeof metricCharts;

export function MetricsChart({ metric, points, className }: { metric: Metric; points: Point[]; className?: string }) {
  const { title, icon: Icon, series } = metricCharts[metric];
  const gradientId = useId();
  const isPercent = metric === "cpu" || metric === "disk";
  const peak = points.reduce((maximum, point) => Math.max(maximum, ...series.map(({ key }) => point[key] ?? 0)), 0);
  const [factor, unit] = isPercent ? [1, "%"] : metric === "memory"
    ? (memoryUnits.find(([limit]) => peak >= limit) ?? memoryUnits[1])
    : (networkUnits.find(([limit]) => peak >= limit) ?? networkUnits[1]);
  const format = (value: number) => `${number.format(value / factor)}${isPercent ? "" : " "}${unit}`;
  const latest = points.at(-1);

  return (
    <Card className={className ? `telemetry-chart ${className}` : "telemetry-chart"} aria-label={title}>
      <div className="telemetry-chart-heading">
        <span className={`telemetry-chart-icon telemetry-chart-icon--${metric}`}><Icon size={18} aria-hidden /></span>
        <div><h2>{title}</h2><p>{unit}</p></div>
        {metric !== "network" && <strong>{latest?.[series[0].key] != null ? format(latest[series[0].key]!) : "—"}</strong>}
      </div>
      {metric === "network" && <ul className="telemetry-legend">{series.map(({ key, name, color }) => (
        <li key={key}><span style={{ backgroundColor: color }} />{name}</li>
      ))}</ul>}
      <div className="telemetry-chart-frame">
        {points.some((point) => series.some(({ key }) => point[key] != null)) ? (
          <ResponsiveContainer width="100%" height="100%" minWidth={0} minHeight={0}>
            <AreaChart data={points} margin={{ top: 6, right: 14, bottom: 4, left: 0 }}>
              <defs>{series.map(({ key, color }) => (
                <linearGradient key={key} id={`${gradientId}-${key}`} x1="0" y1="0" x2="0" y2="1">
                  <stop offset="0%" stopColor={color} stopOpacity={0.25} />
                  <stop offset="100%" stopColor={color} stopOpacity={0.02} />
                </linearGradient>
              ))}</defs>
              <CartesianGrid vertical={false} stroke="var(--border)" strokeDasharray="3 4" />
              <XAxis dataKey="time" type="number" domain={["dataMin", "dataMax"]} tickFormatter={(value) => time.format(value)} minTickGap={34} axisLine={false} tickLine={false} tick={{ fill: "var(--muted)", fontSize: 11 }} />
              <YAxis domain={isPercent ? [0, 100] : [0, "auto"]} tickFormatter={(value) => number.format(value / factor)} width={35} axisLine={false} tickLine={false} tick={{ fill: "var(--muted)", fontSize: 11 }} />
              <Tooltip
                labelFormatter={(value) => time.format(Number(value))}
                formatter={(value, name) => [typeof value === "number" ? format(value) : "—", name]}
                contentStyle={{ backgroundColor: "var(--surface)", border: "1px solid var(--border)", borderRadius: 8, color: "var(--ink)" }}
                labelStyle={{ color: "var(--muted)" }}
              />
              {series.map(({ key, name, color }) => (
                <Area key={key} type="linear" name={name} dataKey={key} stroke={color} strokeWidth={2} fill={`url(#${gradientId}-${key})`} dot={points.length < 3} animationDuration={280} />
              ))}
            </AreaChart>
          </ResponsiveContainer>
        ) : <p className="telemetry-chart-empty">{metric === "network" && points.length ? "Menunggu sampel kedua untuk menghitung laju jaringan." : "Belum ada sampel metrik."}</p>}
      </div>
    </Card>
  );
}
