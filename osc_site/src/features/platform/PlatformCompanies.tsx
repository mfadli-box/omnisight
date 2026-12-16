"use client";

import * as Dialog from "@radix-ui/react-dialog";
import { useRouter } from "next/navigation";
import { useState, type FormEvent } from "react";
import { DataTable } from "@/components/ui/data-table";
import type { PlatformCompany } from "@/lib/platform";
import type { ColumnDef } from "@tanstack/react-table";

const columns: ColumnDef<PlatformCompany>[] = [
  { accessorKey: "code", header: "Kode" },
  { accessorKey: "name", header: "Perusahaan" },
  { id: "status", accessorFn: (company) => company.is_active ? "Aktif" : "Nonaktif", header: "Status" },
];

export function PlatformCompanies({ companies }: { companies: PlatformCompany[] }) {
  const router = useRouter();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function send(action: "companies" | "logout", payload?: object) {
    setError("");
    setBusy(true);
    try {
      const response = await fetch("/api/platform/" + action, {
        method: "POST", headers: { "Content-Type": "application/json" },
        body: payload ? JSON.stringify(payload) : undefined,
      });
      if (response.status === 401) { router.replace("/platform/login"); return; }
      if (!response.ok) {
        setError(response.status === 409 ? "Kode perusahaan atau nama pengguna sudah digunakan."
          : response.status === 400 ? "Periksa isian perusahaan dan administrator." : "Operasi gagal. Silakan coba lagi.");
        return;
      }
      setOpen(false);
      if (action === "logout") router.replace("/platform/login");
      router.refresh();
    } catch { setError("Layanan administrator tidak dapat dihubungi."); }
    finally { setBusy(false); }
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void send("companies", Object.fromEntries(new FormData(event.currentTarget)));
  }

  return <main className="content platform-content">
    <div className="page-heading">
      <div><h1>Perusahaan</h1><p>Kelola perusahaan dan siapkan administrator tenant pertama.</p></div>
      <button className="table-action" disabled={busy} onClick={() => { void send("logout"); }}>Keluar</button>
    </div>
    {!open && error && <p className="error" role="alert">{error}</p>}
    <section className="table-card">
      <Dialog.Root open={open} onOpenChange={(value) => { setError(""); setOpen(value); }}>
        <Dialog.Trigger className="table-action platform-create">Tambah perusahaan</Dialog.Trigger>
        <Dialog.Portal>
          <Dialog.Overlay className="mobile-overlay" />
          <Dialog.Content className="platform-dialog">
            <Dialog.Title>Tambah perusahaan</Dialog.Title>
            <Dialog.Description>Isi identitas perusahaan dan akun administrator tenant awal.</Dialog.Description>
            <form onSubmit={submit}>
              <label>Kode perusahaan<input name="code" required maxLength={32} /></label>
              <label>Nama perusahaan<input name="name" required maxLength={160} /></label>
              <label>URL HRIS (opsional)<input name="hris_url" type="url" maxLength={2048} /></label>
              <label>Nama pengguna administrator<input name="admin_username" required maxLength={64} /></label>
              <label>Nama lengkap administrator<input name="admin_name" required maxLength={160} /></label>
              <label>Kata sandi administrator<input name="admin_password" type="password" autoComplete="new-password" required minLength={12} maxLength={1024} /></label>
              {error && <p className="error" role="alert">{error}</p>}
              <div className="platform-actions">
                <Dialog.Close className="table-action" type="button" disabled={busy}>Batal</Dialog.Close>
                <button className="table-action" disabled={busy}>{busy ? "Menyimpan…" : "Simpan perusahaan"}</button>
              </div>
            </form>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
      <DataTable columns={columns} data={companies} filename="perusahaan" />
    </section>
  </main>;
}
