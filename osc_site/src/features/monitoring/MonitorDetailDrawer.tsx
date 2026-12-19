"use client";

import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle, DialogDescription, DialogClose } from "@/components/ui/dialog";
import { TextField } from "@/components/ui/input";
import { FieldError } from "@/components/ui/field";
import { apiClient } from "@/lib/api-client";
import type { Monitor, Metrics, Incident } from "./types";
import { UptimeBarChart, UptimeBars } from "./UptimeBarChart";
import { IncidentListPanel } from "./IncidentListPanel";

type Props = {
  company: string; monitor: Monitor; metrics?: Metrics; incidents: Incident[] | null;
  refresh: () => void; close: () => void;
};

function Publication({ company, monitor, metrics, refresh }: Props) {
  const publication = metrics?.publication;
  const [label, setLabel] = useState(publication?.label ?? "");
  const [invalid, setInvalid] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  async function save(publish: boolean) {
    setError("");
    if (publish && (!label.trim() || label.length > 80)) {
      setInvalid(true);
      return;
    }
    setBusy(true);
    try {
      await apiClient(`monitoring/monitors/${monitor.monitor_id}/publication`, {
        method: "PUT", headers: { "Content-Type": "application/json", "X-Company-ID": company },
        body: JSON.stringify(publish ? { publish, label: label.trim() } : { publish }),
      });
      refresh();
    } catch { setError("Perubahan publikasi gagal. Periksa izin dan status monitor."); }
    finally { setBusy(false); }
  }
  return <section className="space-y-3">
    <h3 className="font-semibold">Status publik</h3>
    <p>Siapa pun yang memiliki tautan dapat melihat nama publik dan status. Hindari nama internal dan alamat server.</p>
    {publication && <a className="underline" href={`/status/${publication.slug}`} target="_blank" rel="noreferrer">Buka halaman publik</a>}
    <TextField label="Nama publik" value={label} onChange={event => { setLabel(event.target.value); setInvalid(false); }}
      error={invalid ? "Isi nama publik hingga 80 karakter." : undefined} />
    <FieldError>{error}</FieldError>
    <div className="flex flex-wrap gap-2">
      <Button disabled={busy} onClick={() => save(true)}>{publication ? "Ubah nama publik" : "Terbitkan status"}</Button>
      {publication && <Button variant="destructive" disabled={busy} onClick={() => save(false)}>Cabut tautan</Button>}
    </div>
  </section>;
}

export function MonitorDetailDrawer(props: Props) {
  const { monitor, metrics, close } = props;
  return <Dialog open onOpenChange={open => { if (!open) close(); }}>
    <DialogContent className="space-y-4 break-words">
      <DialogTitle className="normal-case">{monitor.name}</DialogTitle>
      <DialogDescription>{monitor.target_url} · Interval {monitor.interval_sec} detik · Timeout {monitor.timeout_sec} detik</DialogDescription>
      {metrics ? <>
        <h3 className="font-semibold">Ketersediaan 30 hari</h3>
        <UptimeBars metrics={metrics} />
        <h3 className="font-semibold">Latensi harian</h3>
        <UptimeBarChart metrics={metrics} />
      </> : <p>Metrik tidak tersedia.</p>}
      <IncidentListPanel {...props} />
      {monitor.is_active && metrics && <Publication key={JSON.stringify(metrics.publication)} {...props} />}
      <DialogClose asChild><Button variant="outline">Tutup</Button></DialogClose>
    </DialogContent>
  </Dialog>;
}
