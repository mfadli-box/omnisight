"use client";

import { CellText } from "@/components/ui/data-table/CellText";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { TextField } from "@/components/ui/input";
import { useState, type ReactNode } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { LoaderCircle, X } from "lucide-react";
import { apiClient } from "@/lib/api-client";
import { roleError, roleFormSchema, type Role, type RoleFormValues } from "@/features/roles/schema";
import type { Company } from "@/types/company";
import styles from "./roles.module.css";

export function RoleDialog({ title, description, busy, wide, onClose, children }: {
  title: string;
  description: string;
  busy: boolean;
  wide?: boolean;
  onClose: () => void;
  children: ReactNode;
}) {
  return <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
      <DialogContent className={wide ? `${styles.dialog} ${styles.wide}` : styles.dialog}>
        <div className={styles.dialogHeading}>
          <div><DialogTitle>{title}</DialogTitle><DialogDescription>{description}</DialogDescription></div>
          <DialogClose asChild><Button type="button" size="icon" variant="ghost" aria-label="Tutup Dialog" disabled={busy}>
            <X size={20} aria-hidden="true" />
          </Button></DialogClose>
        </div>
        {children}
      </DialogContent>
  </Dialog>;
}

type Props = {
  dialog: { kind: "create" } | { kind: "edit" | "delete"; role: Role };
  company: Company;
  onClose: () => void;
  onSaved: (message: string) => void;
};

function writeRole(company: Company, method: "POST" | "PUT" | "DELETE", roleId?: string, body?: object) {
  return apiClient(roleId ? `roles/${encodeURIComponent(roleId)}` : "roles", {
    method,
    headers: { "X-Company-ID": company.id, ...(body ? { "Content-Type": "application/json" } : {}) },
    body: body ? JSON.stringify(body) : undefined,
  });
}

export function RoleFormDialog({ dialog, company, onClose, onSaved }: Props) {
  const existing = "role" in dialog ? dialog.role : undefined;
  const deleting = dialog.kind === "delete";
  const title = deleting ? "Hapus Role" : existing ? "Edit Metadata Role" : "Tambah Role";
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const form = useForm<RoleFormValues>({
    resolver: zodResolver(roleFormSchema),
    defaultValues: {
      role_code: existing?.role_code ?? "",
      role_name: existing?.role_name ?? "",
      description: existing?.description ?? "",
    },
  });
  const { errors, isDirty, isSubmitting } = form.formState;

  const save = form.handleSubmit(async (values) => {
    setError("");
    setBusy(true);
    try {
      await writeRole(company, existing ? "PUT" : "POST", existing?.role_id, {
        ...values, role_code: values.role_code.toUpperCase(), description: values.description || null,
      });
      onSaved(existing ? "Metadata role diperbarui." : "Role berhasil ditambahkan.");
    } catch (error) {
      setError(roleError(error));
    } finally { setBusy(false); }
  });

  async function remove() {
    if (busy || !existing) return;
    setBusy(true);
    setError("");
    try {
      await writeRole(company, "DELETE", existing.role_id);
      onSaved("Role berhasil dihapus.");
    } catch (error) {
      setError(roleError(error, "Role masih memiliki penugasan pengguna."));
    } finally { setBusy(false); }
  }

  return <RoleDialog title={title} description={deleting ? existing?.role_name ?? company.name : company.name} busy={busy} onClose={onClose}>
    <form noValidate onSubmit={deleting ? (event) => { event.preventDefault(); void remove(); } : save}>
      {deleting ? <p className={styles.message}>Role ini beserta matriks izinnya akan dihapus dari perusahaan aktif.</p> :
        <fieldset disabled={isSubmitting} className={styles.form}>
          <TextField label="Nama Role" autoFocus {...form.register("role_name")} error={errors.role_name?.message} />
          <TextField label="Kode Role" autoComplete="off" {...form.register("role_code")} error={errors.role_code?.message} />
          <TextField label="Deskripsi" {...form.register("description")} error={errors.description?.message} />
          <div className={styles.field}><span>Cakupan</span><BadgeScope local={!!existing?.company_id || !existing} company={company} /></div>
        </fieldset>}
      {error && <p className={styles.formError} role="alert">{error}</p>}
      <div className={styles.formActions}>
        <Button type="button" variant="outline" disabled={busy} onClick={onClose}>Batal</Button>
        <Button variant={deleting ? "destructive" : "default"} type="submit"
          disabled={busy || (!deleting && !!existing && !isDirty)}>
          {busy && <LoaderCircle size={16} className="spin" aria-hidden="true" />}
          {busy ? "Memproses…" : deleting ? "Konfirmasi Hapus" : existing ? "Simpan Perubahan" : "Tambah Role"}
        </Button>
      </div>
    </form>
  </RoleDialog>;
}

export function BadgeScope({ local, company }: { local: boolean; company: Company }) {
  return <Badge className={local ? styles.localBadge : styles.globalBadge}><CellText>{local ? company.name : "Global"}</CellText></Badge>;
}
