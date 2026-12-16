"use client";

import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { zodResolver } from "@hookform/resolvers/zod";
import { Controller, useForm, useWatch } from "react-hook-form";
import { LoaderCircle, X } from "lucide-react";
import { SearchableCombobox, type Option } from "@/components/ui/searchable-combobox";
import { apiClient } from "@/lib/api-client";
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
  company: Option;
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
    <button type="button" className={styles.secondary} disabled={saving} onClick={onClose}>Batal</button>
    <button type="submit" className={styles.primary} disabled={saving || blocked}>
      {saving && <LoaderCircle className="spin" size={16} aria-hidden="true" />}
      {saving ? "Menyimpan…" : label}
    </button>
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
      setError(userError(error));
    } finally {
      onBusy(false);
    }
  });

  return <form onSubmit={submit} noValidate>
    <fieldset disabled={isSubmitting} className={styles.formBody}>
      <div className={styles.formGrid}>
        <label className={styles.field}>Username
          <input autoComplete="off" aria-invalid={!!errors.username} {...form.register("username")} />
          {errors.username && <span className={styles.fieldError}>{errors.username.message}</span>}
        </label>
        <label className={styles.field}>Nama lengkap
          <input autoComplete="name" aria-invalid={!!errors.full_name} {...form.register("full_name")} />
          {errors.full_name && <span className={styles.fieldError}>{errors.full_name.message}</span>}
        </label>
        <label className={styles.field}>Email
          <input type="email" autoComplete="email" aria-invalid={!!errors.email} {...form.register("email")} />
          {errors.email && <span className={styles.fieldError}>{errors.email.message}</span>}
        </label>
        <label className={styles.field}>Status
          <select {...form.register("status")}>{Object.entries(statusLabels).map(([status, label]) =>
            <option value={status} key={status}>{label}</option>)}</select>
        </label>
        {!user && <label className={styles.field}>Kata sandi lokal (opsional)
          <input type="password" autoComplete="new-password" aria-invalid={!!errors.password} {...form.register("password")} />
          {errors.password && <span className={styles.fieldError}>{errors.password.message}</span>}
        </label>}
        <Controller control={form.control} name="is_hris_user" render={({ field }) =>
          <div className={styles.field}><span id="user-hris-label">Pengguna HRIS</span>
            <button type="button" role="switch" aria-labelledby="user-hris-label" aria-checked={field.value}
              className={styles.switch} ref={field.ref} onClick={() => field.onChange(!field.value)}><span /></button>
          </div>} />
      </div>
      <section className={styles.section} aria-label="Penempatan utama">
        <h3>Penempatan utama</h3>
        <div className={styles.formGrid}>
          <Controller control={form.control} name="primary_company_id" render={({ field, fieldState }) =>
            <div><SearchableCombobox label="Perusahaan utama" options={[company]} value={field.value} onChange={(id) => {
              field.onChange(id);
              form.setValue("primary_area_id", "", { shouldDirty: true });
            }} />
              {fieldState.error && <p className={styles.fieldError}>{fieldState.error.message}</p>}
            </div>} />
          <Controller control={form.control} name="primary_area_id" render={({ field, fieldState }) =>
            <div><SearchableCombobox label="Area utama" options={placement ? options.areas : []} value={field.value}
              disabled={!placement} onChange={field.onChange} />
              {fieldState.error && <p className={styles.fieldError}>{fieldState.error.message}</p>}
            </div>} />
        </div>
      </section>
      <CompanyRoleAssignment control={form.control} setValue={form.setValue} activeCompanyId={company.id}
        companies={[{ ...company, roles: roleOptions }]}
        error={errors.role_assignments?.message ?? errors.role_assignments?.root?.message} />
    </fieldset>
    {error && <p className={styles.formError} role="alert">{error}</p>}
    <FormActions saving={isSubmitting} blocked={!!user && !isDirty} onClose={onClose} label={user ? "Simpan perubahan" : "Tambah pengguna"} />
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
      <label className={styles.field}>Kata sandi baru
        <input type="password" autoComplete="new-password" aria-invalid={!!errors.password} {...form.register("password")} />
        {errors.password && <span className={styles.fieldError}>{errors.password.message}</span>}
      </label>
      <label className={styles.field}>Konfirmasi kata sandi
        <input type="password" autoComplete="new-password" aria-invalid={!!errors.confirmation} {...form.register("confirmation")} />
        {errors.confirmation && <span className={styles.fieldError}>{errors.confirmation.message}</span>}
      </label>
    </fieldset>
    {error && <p className={styles.formError} role="alert">{error}</p>}
    <FormActions saving={isSubmitting} onClose={onClose} label="Simpan kata sandi" />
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
    {error && <p className={styles.formError} role="alert">{error}</p>}
    <FormActions saving={saving} onClose={onClose} label={status === "ACTIVE" ? "Aktifkan pengguna" : "Nonaktifkan pengguna"} />
  </form>;
}

export function UserFormDialog({ dialog, onClose, ...props }: Props) {
  const [busy, setBusy] = useState(false);
  const title = { create: "Tambah pengguna", edit: "Edit pengguna", password: "Reset kata sandi lokal", status: "Ubah status pengguna" }[dialog.kind];
  const description = dialog.kind === "create" ? props.company.name :
    dialog.kind === "status" ? `Ubah status ${dialog.user.username} menjadi ${dialog.user.status === "ACTIVE" ? "nonaktif" : "aktif"}.` :
    dialog.user.username;
  return <Dialog.Root open onOpenChange={(open) => { if (!open && !busy) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className={styles.overlay} />
      <Dialog.Content className={styles.dialog}>
        <div className={styles.dialogHeading}>
          <div><Dialog.Title>{title}</Dialog.Title><Dialog.Description>{description}</Dialog.Description></div>
          <Dialog.Close asChild><button className={styles.icon} aria-label="Tutup dialog" disabled={busy}><X size={20} /></button></Dialog.Close>
        </div>
        {dialog.kind === "password" ? <PasswordEditor {...props} user={dialog.user} onClose={onClose} onBusy={setBusy} /> :
         dialog.kind === "status" ? <StatusEditor {...props} user={dialog.user} onClose={onClose} onBusy={setBusy} /> :
           <UserEditor {...props} user={dialog.kind === "edit" ? dialog.user : undefined} onClose={onClose} onBusy={setBusy} />}
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
