"use client";

import { useEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import Link from "next/link";
import * as Dialog from "@radix-ui/react-dialog";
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
    <button type="button" className={styles.secondary} onClick={retry}><RefreshCw size={15} /> Muat ulang</button>
  </div>;
}

export function StatusBadge({ active }: { active: boolean }) {
  return <span className={`${styles.status} ${active ? styles.active : styles.inactive}`}>{active ? "Aktif" : "Inaktif"}</span>;
}

export type SettingsNotice = { message: string; error?: boolean; next?: string };

export function SettingsToast({ notice, dismiss }: { notice: SettingsNotice; dismiss: () => void }) {
  const Icon = notice.error ? AlertTriangle : CheckCircle2;
  return <div className={styles.toast}>
    <div role={notice.error ? "alert" : "status"}><Icon size={19} aria-hidden="true" /><span>{notice.message}</span></div>
    {notice.next && <Link href={notice.next}>Masuk kembali</Link>}
    <button type="button" className={styles.iconButton} aria-label="Tutup notifikasi" onClick={dismiss}><X size={16} /></button>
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
  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className={styles.overlay} />
      <Dialog.Content className={styles.dialog}
        onOpenAutoFocus={() => { trigger.current = document.activeElement; }}
        onCloseAutoFocus={(event) => {
          if (trigger.current instanceof HTMLElement && trigger.current.isConnected) {
            event.preventDefault();
            trigger.current.focus();
          }
        }}>
        <div className={styles.dialogHeading}>
          <div><Dialog.Title>{title}</Dialog.Title><Dialog.Description>{description}</Dialog.Description></div>
          <Dialog.Close asChild><button type="button" aria-label="Tutup dialog" className={styles.iconButton} disabled={busy}><X size={19} /></button></Dialog.Close>
        </div>
        {children}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

export function TextField({ label, hint, error, id, ...input }: ComponentProps<"input"> & {
  label: string;
  hint?: string;
  error?: string;
}) {
  const description = error ? `${id}-error` : hint ? `${id}-hint` : undefined;
  return <div className={styles.field}>
    <label htmlFor={id}>{label}</label>
    <input id={id} {...input} aria-invalid={!!error} aria-describedby={description} />
    {error ? <span className={styles.fieldError} id={description}>{error}</span> :
      hint && <span id={description}>{hint}</span>}
  </div>;
}

export function ActiveField(input: ComponentProps<"input">) {
  return <label className={styles.switchField}>
    <span><strong>Status aktif</strong><small>Atur ketersediaan entri ini.</small></span>
    <input {...input} type="checkbox" role="switch" aria-label="Status aktif" />
  </label>;
}

export function FormActions({ busy, disabled }: { busy: boolean; disabled: boolean }) {
  return <div className={styles.formActions}>
    <Dialog.Close asChild><button type="button" className={styles.secondary} disabled={busy}>Batal</button></Dialog.Close>
    <button type="submit" className={styles.primary} disabled={busy || disabled}>
      {busy && <LoaderCircle size={16} className={styles.spinner} aria-hidden="true" />}
      {busy ? "Menyimpan…" : "Simpan perubahan"}
    </button>
  </div>;
}

export function saveSetting(companyId: string, path: string, editing: boolean, body: object) {
  return apiClient<unknown>(path, {
    method: editing ? "PUT" : "POST",
    headers: { "X-Company-ID": companyId, "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}
