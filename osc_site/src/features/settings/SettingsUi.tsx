"use client";

import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Switch } from "@/components/ui/switch";
import { Input } from "@/components/ui/input";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import Link from "next/link";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { AlertTriangle, CheckCircle2, LoaderCircle, RefreshCw, X } from "lucide-react";
import { apiClient } from "@/lib/api-client";
import styles from "./settings.module.css";

export function SettingsSkeleton() {
  return <div className={styles.skeleton} role="status">
    <span className={styles.srOnly}>Memuat data…</span>
    {Array.from({ length: 6 }, (_, index) => <div key={index} />)}
  </div>;
}

export function SettingsError({ message, retry }: { message: string; retry: () => void }) {
  return <div className={styles.loadError} role="alert">
    <AlertTriangle size={18} aria-hidden="true" />
    <span>{message}</span>
    <Button type="button" variant="outline" onClick={retry}><RefreshCw size={15} /> Muat ulang</Button>
  </div>;
}

export function StatusBadge({ active }: { active: boolean }) {
  return <Badge className={`${styles.status} ${active ? styles.active : styles.inactive}`}>{active ? "Aktif" : "Inaktif"}</Badge>;
}

export type SettingsNotice = { message: string; error?: boolean; next?: string };

export function SettingsToast({ notice, dismiss }: { notice: SettingsNotice; dismiss: () => void }) {
  const Icon = notice.error ? AlertTriangle : CheckCircle2;
  return <div className={styles.toast}>
    <div role={notice.error ? "alert" : "status"}><Icon size={19} aria-hidden="true" /><span>{notice.message}</span></div>
    {notice.next && <Link href={notice.next}>Masuk kembali</Link>}
    <Button type="button" size="icon" variant="outline" aria-label="Tutup notifikasi" onClick={dismiss}><X size={16} /></Button>
  </div>;
}

export function useSettingsNotice() {
  const [notice, setNotice] = useState<SettingsNotice | null>(null);
  useEffect(() => {
    if (!notice || notice.next) return;
    const timer = setTimeout(() => setNotice(null), 6500);
    return () => clearTimeout(timer);
  }, [notice]);
  return { notice, setNotice, dismiss: () => setNotice(null) };
}

export function SettingsDialog({ title, description, busy, close, children }: {
  title: string;
  description: string;
  busy: boolean;
  close: () => void;
  children: ReactNode;
}) {
  const trigger = useRef<Element | null>(null);
  return <Dialog open onOpenChange={(open) => { if (!open && !busy) close(); }}>
      <DialogContent className={styles.dialog}
        onOpenAutoFocus={() => { trigger.current = document.activeElement; }}
        onCloseAutoFocus={(event) => {
          if (trigger.current instanceof HTMLElement && trigger.current.isConnected) {
            event.preventDefault();
            trigger.current.focus();
          }
        }}>
        <div className={styles.dialogHeading}>
          <div><DialogTitle>{title}</DialogTitle><DialogDescription>{description}</DialogDescription></div>
          <DialogClose asChild><Button type="button" aria-label="Tutup dialog" size="icon" variant="outline" disabled={busy}><X size={19} /></Button></DialogClose>
        </div>
        {children}
      </DialogContent>
  </Dialog>;
}

export function TextField({ label, hint, error, id, ...input }: ComponentProps<"input"> & {
  label: string;
  hint?: string;
  error?: string;
}) {
  const description = error ? `${id}-error` : hint ? `${id}-hint` : undefined;
  return <Field className={styles.field} data-invalid={!!error}>
    <FieldLabel htmlFor={id}>{label}</FieldLabel>
    <Input id={id} {...input} aria-invalid={!!error} aria-describedby={description} />
    {error ? <FieldError id={description}>{error}</FieldError> :
      hint && <span id={description}>{hint}</span>}
  </Field>;
}

export function ActiveField(props: ComponentProps<typeof Switch>) {
  return <FieldLabel className={styles.switchField} htmlFor="settings-active">
    <span><strong>Status aktif</strong><small>Atur ketersediaan entri ini.</small></span>
    <Switch {...props} id="settings-active" aria-label="Status aktif" />
  </FieldLabel>;
}

export function FormActions({ busy, disabled }: { busy: boolean; disabled: boolean }) {
  return <div className={styles.formActions}>
    <DialogClose asChild><Button type="button" variant="outline" disabled={busy}>Batal</Button></DialogClose>
    <Button type="submit" disabled={busy || disabled}>
      {busy && <LoaderCircle size={16} className={styles.spinner} aria-hidden="true" />}
      {busy ? "Menyimpan…" : "Simpan Perubahan"}
    </Button>
  </div>;
}

export function saveSetting(companyId: string, path: string, editing: boolean, body: object) {
  return apiClient<unknown>(path, {
    method: editing ? "PUT" : "POST",
    headers: { "X-Company-ID": companyId, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}
