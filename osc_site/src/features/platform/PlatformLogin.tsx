"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState, type FormEvent } from "react";

export function PlatformLogin() {
  const router = useRouter();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError("");
    setBusy(true);
    const payload = Object.fromEntries(new FormData(event.currentTarget));
    try {
      const response = await fetch("/api/platform/login", {
        method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload),
      });
      if (!response.ok) {
        setError(response.status === 400 || response.status === 401
          ? "Periksa kata sandi dan kode autentikasi." : "Layanan administrator tidak tersedia.");
        return;
      }
      router.replace("/platform/companies");
      router.refresh();
    } catch { setError("Layanan administrator tidak tersedia."); }
    finally { setBusy(false); }
  }

  return <div className="login-card">
    <h1>Administrator platform</h1>
    <p>Masuk sebagai root dengan kode autentikasi.</p>
    <form onSubmit={submit}>
      <label>Kata sandi root<input name="password" type="password" autoComplete="current-password" minLength={12} maxLength={1024} required /></label>
      <label>Kode autentikasi<input name="mfa_code" inputMode="numeric" autoComplete="one-time-code" pattern="[0-9]{6}" maxLength={6} required /></label>
      {error && <p role="alert" className="error">{error}</p>}
      <button type="submit" disabled={busy}>{busy ? "Memverifikasi…" : "Masuk sebagai root"}</button>
    </form>
    <div className="login-foot"><Link href="/login">Kembali ke login perusahaan</Link></div>
  </div>;
}
