"use client";

import { useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";
import { SearchableCombobox, type Option } from "@/components/ui/searchable-combobox";
import { apiClient, ApiError } from "@/lib/api-client";
import { metrics, operators } from "./alert-api";

const monitorMetrics = ["is_up", "response_time_ms", "status_code"];
type Props = {
  company: string; channel: boolean; monitors: Option[]; agents: Option[];
  close: () => void; saved: () => void;
};

function validEndpoint(raw: string) {
  try {
    const url = new URL(raw);
    return url.protocol === "https:" && !url.port && !url.username && !url.password && !/[?#\\\s]/.test(raw);
  } catch { return false; }
}

export function AlertForm({ company, channel, monitors, agents, close, saved }: Props) {
  const [metric, setMetric] = useState("is_up");
  const [target, setTarget] = useState("");
  const [busy, setBusy] = useState(false);
  const [errors, setErrors] = useState<Record<string, string>>({});
  const monitor = monitorMetrics.includes(metric);
  const options = monitor ? monitors : agents;
  const availability = metric === "is_up";

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const value = (key: string) => String(form.get(key) ?? "").trim();
    const threshold = availability ? 0 : Number(value("threshold"));
    const duration = Number(value("duration"));
    const url = value("url");
    const invalid: Record<string, string> = {};
    if (channel) {
      if (!validEndpoint(url)) invalid.url = "Gunakan URL HTTPS port 443 tanpa kredensial, parameter atau fragmen.";
    } else {
      if (!options.some(option => option.id === target)) invalid.target = "Pilih sumber pemantauan.";
      if (!value("duration") || !Number.isInteger(duration) || duration < 0 || duration > 86400)
        invalid.duration = "Gunakan bilangan bulat dari 0 sampai 86400.";
      if (!availability && (!value("threshold") || !Number.isFinite(threshold) || threshold < 0 ||
          (metric.endsWith("_percent") && threshold > 100)))
        invalid.threshold = metric.endsWith("_percent") ? "Gunakan nilai 0–100." : "Masukkan angka positif atau nol.";
    }
    setErrors(invalid);
    if (Object.keys(invalid).length) return;
    const body = channel ? { type: "webhook", config: { url } } : {
      [monitor ? "monitor_id" : "agent_id"]: target, metric_type: metric,
      condition: availability ? "eq" : value("condition"), threshold_value: threshold, duration_sec: duration,
    };
    setBusy(true);
    try {
      await apiClient(channel ? "monitoring/notification-channels" : "monitoring/alert-rules", {
        method: "POST", headers: { "X-Company-ID": company, "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      saved();
    } catch (error) {
      if (error instanceof ApiError && error.status === 403) setErrors({ form: "Anda tidak memiliki izin membuat data MS03." });
      else if (channel && error instanceof ApiError && error.status === 400) setErrors({ url: "Periksa apakah URL ini diizinkan untuk perusahaan aktif." });
      else setErrors({ form: "Penyimpanan gagal. Periksa sumber dan konfigurasi layanan." });
    } finally { setBusy(false); }
  }

  return <Dialog open onOpenChange={open => { if (!open && !busy) close(); }}>
    <DialogContent>
      <DialogTitle>{channel ? "Tambah webhook" : "Tambah aturan"}</DialogTitle>
      <DialogDescription>{channel
        ? "Webhook yang disimpan langsung aktif untuk insiden perusahaan ini. Gunakan hanya tujuan yang sudah disetujui."
        : "Aturan langsung aktif. Durasi nol memicu insiden pada pemeriksaan pertama yang memenuhi kondisi."}</DialogDescription>
      <form className="mt-4 space-y-4" onSubmit={submit} noValidate>
        {channel ? <TextField name="url" type="url" label="URL webhook" autoComplete="off" error={errors.url} /> : <>
          <Field>
            <FieldLabel htmlFor="metric">Metrik</FieldLabel>
            <NativeSelect id="metric" value={metric} onChange={event => {
              setMetric(event.target.value);
              setTarget("");
              setErrors({});
            }}>
              {Object.entries(metrics).map(([id, label]) => <option key={id} value={id}>{label}</option>)}
            </NativeSelect>
          </Field>
          <SearchableCombobox value={target} onChange={setTarget} options={options}
            label={monitor ? "Monitor" : "Agen"} errorId={errors.target ? "target-error" : undefined}
            emptyMessage="Tidak ada sumber yang tersedia." />
          <FieldError id="target-error">{errors.target}</FieldError>
          {availability ? <p>Insiden dimulai saat layanan DOWN dan selesai saat kembali UP.</p> :
            <div className="grid grid-cols-2 gap-3" key={metric}>
              <Field>
                <FieldLabel htmlFor="condition">Kondisi</FieldLabel>
                <NativeSelect name="condition" id="condition" defaultValue="gte">
                  {Object.entries(operators).map(([id, text]) => <option key={id} value={id}>{text}</option>)}
                </NativeSelect>
              </Field>
              <TextField type="number" step="any" name="threshold" label="Ambang" error={errors.threshold} />
            </div>}
          <TextField type="number" name="duration" label="Durasi (detik)" defaultValue="0" error={errors.duration} />
        </>}
        <FieldError>{errors.form}</FieldError>
        <div className="flex justify-end gap-2">
          <DialogClose asChild><Button disabled={busy} variant="outline">Batal</Button></DialogClose>
          <Button type="submit" disabled={busy}>{channel ? "Aktifkan webhook" : "Simpan aturan"}</Button>
        </div>
      </form>
    </DialogContent>
  </Dialog>;
}
