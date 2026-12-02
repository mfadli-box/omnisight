"use client";

import { useState } from "react";
import { useTenant } from "@/context/TenantContext";
import { shellRequest } from "@/services/tenant";
import { editSchema } from "@/validations/shell.schema";

export default function ProfilePage() {
  const { data, reload } = useTenant();
  const [name, setName] = useState(data?.profile.full_name ?? "");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  return <main className="m-4 max-w-lg panel"><h1 className="section-title">Edit profil</h1>
    <form className="mt-4 space-y-4" onSubmit={async e => {
      e.preventDefault();
      const input = editSchema.safeParse({ full_name: name });
      if (!input.success || !data) return setError("Masukkan nama lengkap.");
      setSaving(true);
      try {
        await shellRequest("profile", data.scope, { method: "PATCH",
          headers: { "Content-Type": "application/json" }, body: JSON.stringify(input.data) });
        reload();
      } catch { setError("Profil gagal disimpan."); setSaving(false); }
    }}><label className="label">Nama lengkap<input className="field mt-1" required maxLength={150}
      value={name} onChange={e => setName(e.target.value)} /></label>
    {error && <p role="alert">{error}</p>}<button disabled={saving} className="primary">Simpan perubahan</button></form>
  </main>;
}
