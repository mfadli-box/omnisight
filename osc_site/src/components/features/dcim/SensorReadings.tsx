"use client";

import { useEffect, useState } from "react";
import { z } from "zod";
import { sensorsSchema } from "@/validations/dcim-sensors.schema";
import { tenantFetch } from "@/services/tenant";

type Sensors = z.infer<typeof sensorsSchema>;
const value = (number: number | null, unit: string) => number === null ? "—" :
  new Intl.NumberFormat("id-ID", { maximumFractionDigits: 1 }).format(number) + " " + unit;

export function SensorReadings({ company }: { company: string }) {
  const [rows, setRows] = useState<Sensors>();
  const [error, setError] = useState(false);
  useEffect(() => {
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    async function refresh() {
      try {
        const data = await tenantFetch("/api/proxy/am/dcim-sensors", { company_id: company, area_id: null },
          { signal: controller.signal });
        if (!data.ok) throw new Error();
        const rows = sensorsSchema.parse(await data.json());
        if (!controller.signal.aborted) {
          setRows(rows);
          setError(false);
        }
      } catch {
        if (!controller.signal.aborted) setError(true);
      } finally {
        if (!controller.signal.aborted) timer = setTimeout(refresh, 15000);
      }
    }
    void refresh();
    return () => { controller.abort(); clearTimeout(timer); };
  }, [company]);
  return <section className="panel">
    <h2 className="section-title">Sensor server</h2>
    {error ? <p role="status" className="text-sm">Pembacaan sensor gagal dimuat.</p> :
      !rows ? <p role="status" className="text-sm">Memuat sensor…</p> :
      !rows.length ? <p className="text-sm text-slate-600">Belum ada laporan sensor server.</p> :
      <ul className="mt-3 grid gap-3 lg:grid-cols-2">
        {rows.map((row, index) => <li key={index} className="min-w-0 break-words rounded-lg border p-3">
          <h3 className="font-medium">{row.host}</h3>
          <dl className="mt-2 grid grid-cols-2 gap-1 text-sm">
            <dt>Suhu CPU</dt><dd>{value(row.cpu_temperature_c, "°C")}</dd>
            <dt>Kipas</dt><dd>{value(row.fan_rpm, "RPM")}</dd>
            <dt>Daya</dt><dd>{value(row.power_watts, "W")}</dd>
          </dl>
          {row.measured_at && <p className="mt-2 text-xs text-slate-600">Diukur {new Date(row.measured_at).toLocaleString("id-ID")}</p>}
          {row.overheated_at && <p className="mt-1 text-sm text-red-800">
            Overheat terakhir {value(row.overheat_temperature_c, "°C")} · {new Date(row.overheated_at).toLocaleString("id-ID")}
          </p>}
        </li>)}
      </ul>}
  </section>;
}
