"use client";

import { useState } from "react";
import { zodResolver } from "@hookform/resolvers/zod";
import { Controller, useForm, useWatch } from "react-hook-form";
import { LoaderCircle, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import type { Company } from "@/types/company";
import { ApiError, apiClient } from "@/lib/api-client";
import {
  passwordResetSchema, statusLabels, userError, userSchema,
  type PasswordResetValues, type UserFormValues, type UserOptions, type UserRecord, type UserStatus,
} from "@/features/users/schema";
import { CompanyRoleAssignment } from "./CompanyRoleAssignment";
import styles from "./users.module.css";

export type UserDialog =
  | { kind: "create" }
  | { kind: "edit" | "password" | "status"; user: UserRecord };

type Props = {
  dialog: UserDialog;
  company: Company;
  options: UserOptions;
  onClose: () => void;
  onSaved: (message: string) => void;
};

function save(companyId: string, userId: string | undefined, payload: object) {
  return apiClient(userId ? `users/${encodeURIComponent(userId)}` : "users", {
    method: userId ? "PUT" : "POST",
    headers: { "Content-Type": "application/json", "X-Company-ID": companyId },
    body: JSON.stringify(payload),
  });
}

function defaults(user?: UserRecord): UserFormValues {
  return {
    username: user?.username ?? "",
    full_name: user?.full_name ?? "",
    email: user?.email ?? "",
    status: user?.status ?? "ACTIVE",
    is_hris_user: user?.is_hris_user ?? false,
    primary_company_id: user?.primary_company_id ?? "",
    primary_area_id: user?.primary_area_id ?? "",
    role_assignments: user?.role_assignments ?? [],
    password: "",
  };
}

function formPayload(values: UserFormValues, previous?: UserFormValues) {
  const { password, primary_company_id, primary_area_id, email, role_assignments, ...metadata } = values;
  const result: Record<string, unknown> = {};
  for (const key of ["username", "full_name", "status", "is_hris_user"] as const) {
    if (!previous || metadata[key] !== previous[key]) result[key] = metadata[key];
  }
  if (!previous || email !== previous.email) result.email = email || null;
  if (!previous || primary_company_id !== previous.primary_company_id || primary_area_id !== previous.primary_area_id) {
    result.primary_company_id = primary_company_id || null;
    result.primary_area_id = primary_area_id || null;
  }
  const roleIds = (items: UserFormValues["role_assignments"]) => items.map((item) => `${item.company_id}/${item.role_id}`).sort().join(",");
  if (!previous || roleIds(role_assignments) !== roleIds(previous.role_assignments)) result.role_assignments = role_assignments;
  if (password) result.password = password;
  return result;
}

function FormActions({ saving, blocked, label, onClose }: {
  saving: boolean; blocked?: boolean; label: string; onClose: () => void;
}) {
  return <div className={styles.formActions}>
    <Button variant="outline" disabled={saving} onClick={onClose}>Batal</Button>
    <Button type="submit" disabled={saving || blocked}>
      {saving && <LoaderCircle className="spin" size={16} aria-hidden="true" />}
      {saving ? "Menyimpan…" : label}
    </Button>
  </div>;
}

function UserEditor({ company, options, user, onClose, onSaved, onBusy }: Omit<Props, "dialog"> & {
  user?: UserRecord;
  onBusy: (saving: boolean) => void;
}) {
  const previous = user ? defaults(user) : undefined;
  const availableAreas = new Set(options.areas.map(({ id }) => id));
  const form = useForm<UserFormValues>({
    resolver: zodResolver(userSchema(company.id, availableAreas, previous)),
    defaultValues: defaults(user),
  });
  const placement = useWatch({ control: form.control, name: "primary_company_id" });
  const { errors, isSubmitting, isDirty } = form.formState;
  const roleOptions = options.roles.map((role) => ({ id: role.role_id, name: `${role.role_name} · ${role.role_code}` }));
  const [error, setError] = useState("");

  const submit = form.handleSubmit(async (values) => {
    const payload = formPayload(values, previous);
    if (Object.keys(payload).length === 0) {
      setError("Belum ada perubahan untuk disimpan.");
      return;
    }
    setError("");
    onBusy(true);
    try {
      await save(company.id, user?.user_id, payload);
      onSaved(user ? "Perubahan pengguna tersimpan." : "Pengguna berhasil ditambahkan.");
    } catch (error) {
      if (error instanceof ApiError && error.status === 409) {
        form.setError("username", { type: "server", message: userError(error) });
      } else {
        setError(userError(error));
      }
    } finally {
      onBusy(false);
    }
  });

  return <form onSubmit={submit} noValidate>
    <fieldset disabled={isSubmitting} className={styles.formBody}>
      <div className={styles.formGrid}>
        <TextField label="Username" autoComplete="off" error={errors.username?.message} {...form.register("username")} />
        <TextField label="Nama Lengkap" autoComplete="name" error={errors.full_name?.message} {...form.register("full_name")} />
        <TextField label="Email" type="email" autoComplete="email" error={errors.email?.message} {...form.register("email")} />
        <Field>
          <FieldLabel htmlFor="user-editor-status">Status</FieldLabel>
          <NativeSelect id="user-editor-status" {...form.register("status")}>
            {Object.entries(statusLabels).map(([status, label]) => <option value={status} key={status}>{label}</option>)}
          </NativeSelect>
        </Field>
        {!user && <TextField label="Kata Sandi Lokal (opsional)" type="password" autoComplete="new-password"
          error={errors.password?.message} {...form.register("password")} />}
        <Controller control={form.control} name="is_hris_user" render={({ field }) =>
          <div className={styles.field}><span id="user-hris-label">Pengguna HRIS</span>
            <button type="button" role="switch" aria-labelledby="user-hris-label" aria-checked={field.value}
              className={styles.switch} ref={field.ref} onClick={() => field.onChange(!field.value)}><span /></button>
          </div>} />
      </div>
      <section className={styles.section} aria-label="Penempatan Utama">
        <h3>Penempatan Utama</h3>
        <div className={styles.formGrid}>
          <Controller control={form.control} name="primary_company_id" render={({ field, fieldState }) => {
            const errorId = fieldState.error ? "user-primary-company-error" : undefined;
            return <Field data-invalid={fieldState.invalid}>
              <SearchableCombobox label="Perusahaan Utama" triggerRef={field.ref} errorId={errorId}
                options={[{ ...company, keywords: company.code ? [company.code] : [] }]} value={field.value} onChange={(id) => {
                  field.onChange(id);
                  form.setValue("primary_area_id", "", { shouldDirty: true });
                }} />
              <FieldError id={errorId}>{fieldState.error?.message}</FieldError>
            </Field>;
          }} />
          <Controller control={form.control} name="primary_area_id" render={({ field, fieldState }) => {
            const errorId = fieldState.error ? "user-primary-area-error" : undefined;
            return <Field data-invalid={fieldState.invalid}>
              <SearchableCombobox label="Area Utama" options={placement ? options.areas : []} value={field.value}
                triggerRef={field.ref} errorId={errorId} disabled={!placement} onChange={field.onChange} />
              <FieldError id={errorId}>{fieldState.error?.message}</FieldError>
            </Field>;
          }} />
        </div>
      </section>
      <CompanyRoleAssignment control={form.control} setValue={form.setValue} activeCompanyId={company.id}
        companies={[{ ...company, keywords: company.code ? [company.code] : [], roles: roleOptions }]}
        error={errors.role_assignments?.message ?? errors.role_assignments?.root?.message} />
    </fieldset>
    <FieldError className="mt-3">{error}</FieldError>
    <FormActions saving={isSubmitting} blocked={!!user && !isDirty} onClose={onClose} label={user ? "Simpan perubahan" : "Tambah Pengguna"} />
  </form>;
}

function PasswordEditor({ company, user, onClose, onSaved, onBusy }: Pick<Props, "company" | "onClose" | "onSaved"> & {
  user: UserRecord; onBusy: (saving: boolean) => void;
}) {
  const form = useForm<PasswordResetValues>({
    resolver: zodResolver(passwordResetSchema), defaultValues: { password: "", confirmation: "" },
  });
  const { errors, isSubmitting } = form.formState;
  const [error, setError] = useState("");

  return <form noValidate onSubmit={form.handleSubmit(async ({ password }) => {
    setError(""); onBusy(true);
    try {
      await save(company.id, user.user_id, { password });
      onSaved("Kata sandi lokal diperbarui.");
    } catch (error) { setError(userError(error)); }
    finally { onBusy(false); }
  })}>
    <fieldset className={styles.formBody} disabled={isSubmitting}>
      <TextField label="Kata Sandi Baru" type="password" autoComplete="new-password"
        error={errors.password?.message} {...form.register("password")} />
      <TextField label="Konfirmasi Kata Sandi" type="password" autoComplete="new-password"
        error={errors.confirmation?.message} {...form.register("confirmation")} />
    </fieldset>
    <FieldError className="mt-3">{error}</FieldError>
    <FormActions saving={isSubmitting} onClose={onClose} label="Simpan Kata Sandi" />
  </form>;
}

function StatusEditor({ company, user, onClose, onSaved, onBusy }: Pick<Props, "company" | "onClose" | "onSaved"> & {
  user: UserRecord; onBusy: (saving: boolean) => void;
}) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const status: UserStatus = user.status === "ACTIVE" ? "INACTIVE" : "ACTIVE";
  return <form onSubmit={async (event) => {
    event.preventDefault();
    if (saving) return;
    setError(""); setSaving(true); onBusy(true);
    try {
      await save(company.id, user.user_id, { status });
      onSaved(`Status pengguna diubah menjadi ${statusLabels[status].toLowerCase()}.`);
    } catch (error) { setError(userError(error)); }
    finally { setSaving(false); onBusy(false); }
  }}>
    <FieldError className="mt-3">{error}</FieldError>
    <FormActions saving={saving} onClose={onClose} label={status === "ACTIVE" ? "Aktifkan Pengguna" : "Nonaktifkan Pengguna"} />
  </form>;
}

export function UserFormDialog({ dialog, onClose, ...props }: Props) {
  const [busy, setBusy] = useState(false);
  const title = { create: "Tambah Pengguna", edit: "Edit Pengguna", password: "Reset Kata Sandi Lokal", status: "Ubah Status Pengguna" }[dialog.kind];
  const description = dialog.kind === "create" ? props.company.name :
    dialog.kind === "status" ? `Ubah Status ${dialog.user.username} menjadi ${dialog.user.status === "ACTIVE" ? "nonaktif" : "aktif"}.` :
    dialog.user.username;
  return <Dialog open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <DialogContent className={styles.dialog}>
      <div className={styles.dialogHeading}>
        <div><DialogTitle>{title}</DialogTitle><DialogDescription>{description}</DialogDescription></div>
        <DialogClose asChild>
          <Button variant="outline" size="icon" aria-label="Tutup Dialog" disabled={busy}><X size={18} aria-hidden="true" /></Button>
        </DialogClose>
      </div>
      {dialog.kind === "password" ? <PasswordEditor {...props} user={dialog.user} onClose={onClose} onBusy={setBusy} /> :
       dialog.kind === "status" ? <StatusEditor {...props} user={dialog.user} onClose={onClose} onBusy={setBusy} /> :
         <UserEditor {...props} user={dialog.kind === "edit" ? dialog.user : undefined} onClose={onClose} onBusy={setBusy} />}
    </DialogContent>
  </Dialog>;
}
