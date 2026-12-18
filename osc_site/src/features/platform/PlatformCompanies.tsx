"use client";

import { hrisHint } from "@/lib/hris-url";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useMemo, useRef, useState, type FormEvent } from "react";
import { LogOut, Pencil, Plus, UserPlus } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { CellText, DataTable } from "@/components/ui/data-table";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";
import { NativeSelect } from "@/components/ui/native-select";
import type { PlatformCompany } from "@/lib/platform";
import type { ColumnDef } from "@tanstack/react-table";
import type { ZodError } from "zod";
import { platformCompanyCreateSchema, platformCompanyUpdateSchema, platformTenantSuperAdminSchema } from "./company-schema";

type CompanyDialog = { kind: "create" } | { kind: "edit" | "super-admin"; company: PlatformCompany };
type PlatformAction = "companies" | "super-admins" | "logout";
type FieldErrors = Partial<Record<string, string>>;

const companyColumns: ColumnDef<PlatformCompany>[] = [
  { accessorKey: "code", header: "Kode", enableColumnFilter: false,
    cell: ({ row }) => <code className="platform-company-code"><CellText>{row.original.code}</CellText></code> },
  { accessorKey: "name", header: "Nama Perusahaan", enableColumnFilter: false, enableHiding: false },
  {
    id: "status", accessorFn: (company) => company.is_active ? "Aktif" : "Nonaktif", header: "Status",
    filterFn: "equalsString",
    meta: { filterOptions: [{ value: "Aktif", label: "Aktif" }, { value: "Nonaktif", label: "Nonaktif" }] },
    cell: ({ row, getValue }) => <Badge className="platform-company-status" data-active={row.original.is_active}>
      <span className="telemetry-dot" aria-hidden="true" />{getValue<string>()}
    </Badge>,
  },
];

export function PlatformCompanies({ companies }: { companies: PlatformCompany[] }) {
  const router = useRouter();
  const [dialog, setDialog] = useState<CompanyDialog | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [fieldErrors, setFieldErrors] = useState<FieldErrors>({});
  const [notice, setNotice] = useState<"company-updated" | "super-admin-created" | null>(null);
  const dialogTrigger = useRef<HTMLButtonElement>(null);
  const createButton = useRef<HTMLButtonElement>(null);
  const editedCompany = dialog?.kind === "edit" ? dialog.company : null;
  const superAdminCompany = dialog?.kind === "super-admin" ? dialog.company : null;
  const title = editedCompany ? "Edit Perusahaan" : superAdminCompany ? "Buat Super Admin" : "Tambah Perusahaan";
  const description = editedCompany ? "Perbarui data perusahaan. Kosongkan URL HRIS untuk melepas integrasi."
    : superAdminCompany ? `Buat akun lokal untuk mengelola ${superAdminCompany.name}. Gunakan login perusahaan untuk masuk.`
    : "Isi identitas perusahaan dan akun Company Admin awal.";
  const openDialog = useCallback((trigger: HTMLButtonElement, next: CompanyDialog) => {
    dialogTrigger.current = trigger;
    setError("");
    setFieldErrors({});
    setNotice(null);
    setDialog(next);
  }, []);
  const columns = useMemo<ColumnDef<PlatformCompany>[]>(() => [
    ...companyColumns,
    {
      id: "actions", header: "Tindakan", enableHiding: false,
      cell: ({ row: { original: company } }) => <div className="flex gap-2">
        <Button variant="outline" disabled={busy} aria-label={`Edit Perusahaan ${company.name}`}
          onClick={(event) => openDialog(event.currentTarget, { kind: "edit", company })}>
          <Pencil size={15} aria-hidden="true" /> Edit
        </Button>
        <Button variant="outline" disabled={busy} aria-label={`Buat Admin untuk ${company.name}`}
          onClick={(event) => openDialog(event.currentTarget, { kind: "super-admin", company })}>
          <UserPlus size={15} aria-hidden="true" /> Buat Admin
        </Button>
      </div>,
    },
  ], [busy, openDialog]);

  async function send(action: PlatformAction, method: "POST" | "PATCH", payload?: object) {
    setError("");
    setBusy(true);
    try {
      const response = await fetch("/api/platform/" + action, {
        method, headers: { "Content-Type": "application/json" },
        body: payload ? JSON.stringify(payload) : undefined,
      });
      if (response.status === 401) { router.replace("/platform/login"); return; }
      if (response.status === 409 && method === "PATCH") {
        setFieldErrors({ code: "Kode perusahaan sudah digunakan." });
        return;
      }
      if (response.status === 409 && action === "super-admins") {
        setFieldErrors({ admin_username: "Nama pengguna sudah digunakan." });
        return;
      }
      if (!response.ok) {
        setError(response.status === 409 ? "Kode perusahaan atau nama pengguna sudah digunakan."
          : response.status === 404 && action !== "logout" ? "Perusahaan tidak ditemukan."
          : response.status === 400 && action === "super-admins" ? "Periksa isian akun Super Admin."
          : response.status === 400 && method === "PATCH" ? "Periksa kode dan nama perusahaan. Pastikan URL HRIS terdaftar di server."
          : response.status === 400 ? "Periksa isian perusahaan dan administrator. Jika diisi, URL HRIS harus terdaftar di server."
          : "Operasi gagal. Silakan coba lagi.");
        return;
      }
      setDialog(null);
      if (method === "PATCH") setNotice("company-updated");
      if (action === "super-admins") setNotice("super-admin-created");
      if (action === "logout") router.replace("/platform/login");
      if (action !== "super-admins") router.refresh();
    } catch { setError("Layanan administrator tidak dapat dihubungi."); }
    finally { setBusy(false); }
  }

  function showValidation(error: ZodError, form: HTMLFormElement) {
    const messages: FieldErrors = {};
    for (const issue of error.issues) {
      const name = issue.path[0];
      if (typeof name === "string") messages[name] ??= issue.message;
    }
    setFieldErrors(messages);
    const firstInvalid = form.elements.namedItem(Object.keys(messages)[0] ?? "");
    if (firstInvalid instanceof HTMLElement) firstInvalid.focus();
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError("");
    setFieldErrors({});
    const form = new FormData(event.currentTarget);
    if (superAdminCompany) {
      const parsed = platformTenantSuperAdminSchema.safeParse({ ...Object.fromEntries(form), company_id: superAdminCompany.company_id });
      if (!parsed.success) { showValidation(parsed.error, event.currentTarget); return; }
      void send("super-admins", "POST", parsed.data);
      return;
    }
    if (!editedCompany) {
      const parsed = platformCompanyCreateSchema.safeParse(Object.fromEntries(form));
      if (!parsed.success) { showValidation(parsed.error, event.currentTarget); return; }
      void send("companies", "POST", parsed.data);
      return;
    }

    const changes: Partial<Omit<PlatformCompany, "company_id">> = {};
    const code = String(form.get("code"));
    const name = String(form.get("name"));
    const hrisUrl = String(form.get("hris_url"));
    const isActive = form.get("is_active") === "true";
    if (code !== editedCompany.code) changes.code = code;
    if (name !== editedCompany.name) changes.name = name;
    if (hrisUrl !== (editedCompany.hris_url ?? "")) changes.hris_url = hrisUrl.trim() || null;
    if (isActive !== editedCompany.is_active) changes.is_active = isActive;
    if (!Object.keys(changes).length) {
      setDialog(null);
      return;
    }
    const parsed = platformCompanyUpdateSchema.safeParse({ company_id: editedCompany.company_id, ...changes });
    if (!parsed.success) { showValidation(parsed.error, event.currentTarget); return; }
    void send("companies", "PATCH", parsed.data);
  }

  return <main className="content platform-content">
    <header className="studio-section-heading studio-dashboard-heading">
      <h1 id="platform-companies-title">Perusahaan</h1>
      <Button variant="outline" disabled={busy} onClick={() => { void send("logout", "POST"); }}>
        <LogOut size={15} aria-hidden="true" /> Keluar
      </Button>
    </header>
    {!dialog && error && <FieldError className="mb-3">{error}</FieldError>}
    {notice === "company-updated" && <p role="status" className="mb-3">Perubahan perusahaan disimpan.</p>}
    {notice === "super-admin-created" && <p role="status" className="mb-3">
      Akun Super Admin berhasil dibuat. <Link className="underline" href="/login">Buka login perusahaan</Link>
    </p>}
    <Card className="studio-section" aria-labelledby="platform-companies-title">
      <Dialog open={dialog !== null} onOpenChange={(value) => {
        if (busy || value) return;
        setError("");
        setDialog(null);
      }}>
        <DataTable columns={columns} data={companies} filename="perusahaan" tableLabel="Daftar perusahaan"
          searchPlaceholder="Cari kode atau nama perusahaan…" emptyMessage="Belum ada perusahaan."
          actions={<Button ref={createButton} disabled={busy} onClick={(event) => openDialog(event.currentTarget, { kind: "create" })}>
            <Plus size={16} aria-hidden="true" /> Tambah Perusahaan
          </Button>} />
        <DialogContent onCloseAutoFocus={(event) => {
          event.preventDefault();
          (dialogTrigger.current?.isConnected ? dialogTrigger.current : createButton.current)?.focus();
        }}>
          <DialogTitle>{title}</DialogTitle>
          <DialogDescription>{description}</DialogDescription>
          <form className="mt-3 grid gap-3" key={dialog?.kind} noValidate onSubmit={submit} onChange={(event) => {
            const field = event.target;
            if (field instanceof HTMLInputElement && fieldErrors[field.name]) {
              setFieldErrors((current) => ({ ...current, [field.name]: undefined }));
            }
          }}>
            {!superAdminCompany && <>
              <TextField label="Kode Perusahaan" name="code" required maxLength={32}
                defaultValue={editedCompany?.code} disabled={busy} error={fieldErrors.code} />
              <TextField label="Nama Perusahaan" name="name" required maxLength={160}
                defaultValue={editedCompany?.name} disabled={busy} error={fieldErrors.name} />
              <TextField label="URL HRIS (opsional)" name="hris_url" type="url" inputMode="url" maxLength={2048}
                aria-describedby="platform-hris-hint" defaultValue={editedCompany?.hris_url ?? ""} disabled={busy} error={fieldErrors.hris_url} />
              <p className="text-sm text-[var(--muted)]" id="platform-hris-hint">{hrisHint}</p>
            </>}
            {editedCompany ? <Field>
              <FieldLabel htmlFor="platform-company-status">Status Perusahaan</FieldLabel>
              <NativeSelect id="platform-company-status" name="is_active" defaultValue={String(editedCompany.is_active)} disabled={busy}>
                <option value="true">Aktif</option><option value="false">Nonaktif</option>
              </NativeSelect>
            </Field> : <>
              <TextField label="Login Admin" name="admin_username" required maxLength={64}
                disabled={busy} error={fieldErrors.admin_username} />
              <TextField label="Nama Admin" name="admin_name" required maxLength={160}
                disabled={busy} error={fieldErrors.admin_name} />
              <TextField label="Kata Sandi" name="admin_password" type="password" autoComplete="new-password"
                required minLength={12} maxLength={1024} disabled={busy} error={fieldErrors.admin_password} />
            </>}
            <FieldError>{error}</FieldError>
            <div className="flex justify-end gap-2">
              <DialogClose asChild><Button variant="outline" disabled={busy}>Batal</Button></DialogClose>
              <Button type="submit" disabled={busy}>
                {busy ? "Menyimpan…" : superAdminCompany ? "Buat akun" : "Simpan Perusahaan"}
              </Button>
            </div>
          </form>
        </DialogContent>
      </Dialog>
    </Card>
  </main>;
}
