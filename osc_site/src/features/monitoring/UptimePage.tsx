"use client";

import * as Dialog from "@radix-ui/react-dialog";
import { useEffect, useState } from "react";
import { useForm } from "react-hook-form";
import { apiClient } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import { MonitorDetailDrawer } from "./MonitorDetailDrawer";
import { MonitorTable } from "./MonitorTable";
import type { Metrics, Monitor } from "./types";

type Form = Pick<Monitor, "name" | "type" | "target_url" | "interval_sec" | "timeout_sec">;

function MonitorForm({
  company,
  monitor,
  close,
  saved,
}: {
  company: string;
  monitor: Monitor | null;
  close: () => void;
  saved: () => void;
}) {
  const [error, setError] = useState("");
  const { register, handleSubmit, formState: { isSubmitting } } = useForm<Form>({
    defaultValues: monitor ?? { name: "", type: "http", target_url: "", interval_sec: 60, timeout_sec: 10 },
  });

  async function save(values: Form) {
    if (values.timeout_sec > values.interval_sec) {
      setError("Timeout tidak boleh melebihi interval.");
      return;
    }
    try {
      await apiClient(`monitoring/monitors${monitor ? `/${monitor.monitor_id}` : ""}`, {
        method: monitor ? "PUT" : "POST",
        headers: { "Content-Type": "application/json", "X-Company-ID": company },
        body: JSON.stringify(values),
      });
      saved();
      close();
    } catch {
      setError("Penyimpanan gagal. Periksa data dan izin akses Anda.");
    }
  }

  return (
    <Dialog.Root open onOpenChange={(open) => { if (!open) close(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-40 bg-black/50" />
        <Dialog.Content className="fixed left-1/2 top-1/2 z-50 w-[95%] max-w-lg -translate-x-1/2 -translate-y-1/2 rounded bg-white p-6 dark:bg-slate-900">
          <Dialog.Title className="text-xl font-bold">{monitor ? "Ubah monitor" : "Tambah monitor"}</Dialog.Title>
          <Dialog.Description>Konfigurasi target pemeriksaan layanan.</Dialog.Description>
          <form className="mt-4 space-y-3" onSubmit={handleSubmit(save)}>
            <label className="block text-sm">
              Nama layanan
              <input required className="mt-1 w-full rounded border bg-transparent p-2" {...register("name", { maxLength: 120 })} />
            </label>
            <label className="block text-sm">
              Target URL/IP
              <input required className="mt-1 w-full rounded border bg-transparent p-2" {...register("target_url", { maxLength: 2048 })} />
            </label>
            <label className="block text-sm">
              Interval polling (detik)
              <input required type="number" className="mt-1 w-full rounded border bg-transparent p-2" {...register("interval_sec", { valueAsNumber: true, min: 1, max: 86400 })} />
            </label>
            <label className="block text-sm">
              Timeout (detik)
              <input required type="number" className="mt-1 w-full rounded border bg-transparent p-2" {...register("timeout_sec", { valueAsNumber: true, min: 1, max: 30 })} />
            </label>
            <label className="block">
              Tipe
              <select className="w-full rounded border bg-transparent p-2" {...register("type")}>
                <option value="http">HTTP</option>
                <option value="https">HTTPS</option>
                <option value="tcp">TCP</option>
                <option value="icmp">Ping</option>
                <option value="dns">DNS</option>
              </select>
            </label>
            {error && <p role="alert">{error}</p>}
            <button disabled={isSubmitting} className="rounded bg-blue-600 px-4 py-2 text-white">Simpan</button>{" "}
            <Dialog.Close type="button">Batal</Dialog.Close>
          </form>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

type Snapshot = { monitors: Monitor[]; metrics: Record<string, Metrics>; error: string };
const EMPTY: Snapshot = { monitors: [], metrics: {}, error: "" };

async function fetchSnapshot(company: string, signal: AbortSignal): Promise<Snapshot> {
  const request = { headers: { "X-Company-ID": company }, signal };
  const monitors: Monitor[] = [];
  let page = 1;
  let result: { items: Monitor[]; total: number };
  do {
    result = await apiClient(`monitoring/monitors?page=${page}&page_size=100`, request);
    monitors.push(...result.items);
    page++;
  } while (monitors.length < result.total && result.items.length);

  const rows = await Promise.allSettled(monitors.map(
    (monitor) => apiClient<Metrics>(`monitoring/monitors/${monitor.monitor_id}/metrics`, request),
  ));
  return {
    monitors,
    metrics: Object.fromEntries(rows.flatMap(
      (row, index) => row.status === "fulfilled" ? [[monitors[index].monitor_id, row.value]] : [],
    )),
    error: rows.some((row) => row.status === "rejected") ? "Sebagian metrik tidak tersedia." : "",
  };
}

function UptimeContent({ company }: { company: string | null }) {
  const [{ monitors, metrics, error }, setSnapshot] = useState(EMPTY);
  const [selected, setSelected] = useState<Monitor | null>(null);
  const [editing, setEditing] = useState<Monitor | null | undefined>(undefined);
  const [revision, setRevision] = useState(0);

  useEffect(() => {
    if (!company) return;
    const controller = new AbortController();
    const { signal } = controller;
    const refresh = () => {
      void fetchSnapshot(company, signal).then(
        (snapshot) => { if (!signal.aborted) setSnapshot(snapshot); },
        () => { if (!signal.aborted) setSnapshot({ ...EMPTY, error: "Data monitor tidak tersedia." }); },
      );
    };
    refresh();
    const timer = setInterval(refresh, 30_000);
    return () => { controller.abort(); clearInterval(timer); };
  }, [company, revision]);

  const values = Object.values(metrics);
  const checks = values.reduce((total, item) => total + item.check_count, 0);
  const up = values.reduce((total, item) => total + item.up_count, 0);
  const latency = values.reduce((total, item) => total + (item.average_response_time_ms ?? 0) * item.check_count, 0);
  const online = monitors.filter((item) => item.is_active && metrics[item.monitor_id]?.latest_check?.is_up === true).length;
  const down = monitors.filter((item) => item.is_active && metrics[item.monitor_id]?.latest_check?.is_up === false).length;

  return (
    <main className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold">Uptime &amp; Telemetry Monitor</h1>
          <p>Diperbarui setiap 30 detik · periode 30 hari</p>
        </div>
        <button disabled={!company} className="rounded bg-blue-600 px-4 py-2 text-white" onClick={() => setEditing(null)}>Tambah monitor</button>
      </div>
      {error && <p role="alert" className="text-red-600">{error}</p>}
      <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
        {[
          ["Overall uptime", checks ? `${(100 * up / checks).toFixed(2)}%` : "—"],
          ["Average latency", checks ? `${(latency / checks).toFixed(0)} ms` : "—"],
          ["Total monitors", `${monitors.length} (${online} UP / ${down} DOWN)`],
          ["Active incidents", "Tidak tersedia"],
        ].map(([label, value]) => (
          <div key={label} className="rounded-lg border p-5">
            <p>{label}</p><strong className="text-xl">{value}</strong>
          </div>
        ))}
      </div>
      <section className="rounded-lg border p-4">
        <h2 className="mb-4 text-lg font-semibold">Daftar monitor</h2>
        <MonitorTable monitors={monitors} metrics={metrics} detail={setSelected} edit={setEditing} />
      </section>
      <MonitorDetailDrawer monitor={selected} metrics={selected ? metrics[selected.monitor_id] : undefined} close={() => setSelected(null)} />
      {company && editing !== undefined && (
        <MonitorForm company={company} monitor={editing} close={() => setEditing(undefined)} saved={() => setRevision((value) => value + 1)} />
      )}
    </main>
  );
}

export default function UptimePage() {
  const company = useCompanyStore((state) => state.currentCompanyId);
  return <UptimeContent key={company} company={company} />;
}
