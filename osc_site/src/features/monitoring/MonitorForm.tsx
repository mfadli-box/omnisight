"use client";

import { useState } from "react";
import { Controller, useForm } from "react-hook-form";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle, DialogDescription, DialogClose } from "@/components/ui/dialog";
import { Field, FieldLabel, FieldError } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";
import { Switch } from "@/components/ui/switch";
import { apiClient } from "@/lib/api-client";
import type { Monitor } from "./types";

type Form = Omit<Monitor, "monitor_id">;

function validTarget(value: string, type: string) {
  if (!value || /\s/.test(value) || new TextEncoder().encode(value).length > 2048) return "Isi target tanpa spasi, maksimal 2048 byte.";
  if (type === "tcp") {
    const port = Number(value.split(":").pop());
    return /^(\[[\da-f:]+\]|[\w.-]+):\d+$/i.test(value) && port > 0 && port <= 65535 || "Gunakan host dan port, misalnya server.local:443.";
  }
  if (type === "dns") return /^[\w.-]+$/.test(value) && !/^[\d.]+$/.test(value) || "Gunakan nama domain.";
  if (type === "icmp") return /^[\w.:-]+$/.test(value) || "Gunakan alamat IP atau nama host.";
  try {
    const url = new URL(value);
    if ((value.startsWith("https://") || (type === "http" && value.startsWith("http://"))) &&
        !url.username && !url.password && !/[#\\]/.test(value) && url.port !== "0") return true;
  } catch {}
  return "Gunakan URL " + type.toUpperCase() + " tanpa kredensial atau fragmen.";
}

export function MonitorForm({ company, monitor, close, saved }: {
  company: string; monitor: Monitor | null; close: () => void; saved: () => void;
}) {
  const [error, setError] = useState("");
  const { register, handleSubmit, control, formState: { errors, isSubmitting } } = useForm<Form>({
    defaultValues: {
      name: monitor?.name ?? "", type: monitor?.type ?? "http", target_url: monitor?.target_url ?? "",
      interval_sec: monitor?.interval_sec ?? 60, timeout_sec: monitor?.timeout_sec ?? 10, is_active: monitor?.is_active ?? true,
    },
  });
  async function save(values: Form) {
    setError("");
    try {
      await apiClient(`monitoring/monitors${monitor ? "/" + monitor.monitor_id : ""}`, {
        method: monitor ? "PUT" : "POST",
        headers: { "Content-Type": "application/json", "X-Company-ID": company },
        body: JSON.stringify(values),
      });
      saved();
      close();
    } catch { setError("Penyimpanan gagal. Periksa target dan izin akses Anda."); }
  }
  return <Dialog open onOpenChange={open => { if (!open) close(); }}>
    <DialogContent>
      <DialogTitle>{monitor ? "Ubah monitor" : "Tambah monitor"}</DialogTitle>
      <DialogDescription>Target harus diizinkan pada agen. {monitor && "Mengubah tipe, mengganti target atau menonaktifkan monitor akan mencabut tautan publik."}</DialogDescription>
      <form className="mt-4 space-y-4" noValidate onSubmit={handleSubmit(save)}>
        <TextField label="Nama layanan" error={errors.name?.message} {...register("name", {
          validate: value => !!value.trim() && value.length <= 120 || "Isi nama layanan hingga 120 karakter.",
        })} />
        <Field>
          <FieldLabel htmlFor="probe-type">Tipe</FieldLabel>
          <NativeSelect id="probe-type" {...register("type", { deps: "target_url" })}>
            {["http", "https", "tcp", "icmp", "dns"].map(type => <option key={type} value={type}>{type.toUpperCase()}</option>)}
          </NativeSelect>
        </Field>
        <TextField label="Target URL/IP" error={errors.target_url?.message} {...register("target_url", {
          validate: (value, form) => validTarget(value, form.type),
        })} />
        <div className="grid gap-3 sm:grid-cols-2">
          <TextField label="Interval (detik)" type="number" error={errors.interval_sec?.message} {...register("interval_sec", {
            valueAsNumber: true, deps: "timeout_sec",
            validate: v => Number.isInteger(v) && v >= 1 && v <= 86400 || "Gunakan 1–86400 detik.",
          })} />
          <TextField label="Timeout (detik)" type="number" error={errors.timeout_sec?.message} {...register("timeout_sec", {
            valueAsNumber: true,
            validate: (v, form) => Number.isInteger(v) && v >= 1 && v <= 30
              ? v <= form.interval_sec || "Timeout tidak boleh melebihi interval." : "Gunakan 1–30 detik.",
          })} />
        </div>
        <Field>
          <FieldLabel htmlFor="monitor-active">Monitor aktif</FieldLabel>
          <Controller control={control} name="is_active" render={({ field }) =>
            <Switch id="monitor-active" checked={field.value} onCheckedChange={field.onChange} />} />
        </Field>
        <FieldError>{error}</FieldError>
        <div className="flex justify-end gap-2">
          <DialogClose asChild><Button variant="outline">Batal</Button></DialogClose>
          <Button type="submit" disabled={isSubmitting}>Simpan</Button>
        </div>
      </form>
    </DialogContent>
  </Dialog>;
}
