"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { FieldError } from "@/components/ui/field";
import { TextField } from "@/components/ui/input";

export function PlatformLogin() {
  const router = useRouter();
  const [error, setError] = useState("");
  const [fieldErrors, setFieldErrors] = useState<{ password?: string; mfa_code?: string }>({});
  const [busy, setBusy] = useState(false);

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setError("");
    const payload = Object.fromEntries(new FormData(event.currentTarget));
    const password = String(payload.password ?? "");
    const code = String(payload.mfa_code ?? "");
    const errors = {
      password: new TextEncoder().encode(password).length >= 12 && new TextEncoder().encode(password).length <= 1024
        ? undefined : "Kata sandi harus terdiri dari 12 sampai 1.024 byte.",
      mfa_code: /^\d{6}$/.test(code) ? undefined : "Masukkan kode autentikasi 6 digit.",
    };
    setFieldErrors(errors);
    if (errors.password || errors.mfa_code) {
      const field = event.currentTarget.elements.namedItem(errors.password ? "password" : "mfa_code");
      if (field instanceof HTMLElement) field.focus();
      return;
    }
    setBusy(true);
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
    <h1>Administrator Platform</h1>
    <p>Masuk dengan kode autentikasi.</p>
    <form noValidate onSubmit={submit} onChange={(event) => {
      const target = event.target;
      if (target instanceof HTMLInputElement && (target.name === "password" || target.name === "mfa_code")) {
        setFieldErrors((current) => ({ ...current, [target.name]: undefined }));
        setError("");
      }
    }}>
      <TextField label="Kata Sandi" name="password" type="password" autoComplete="current-password" required disabled={busy} error={fieldErrors.password} />
      <TextField label="Kode Autentikasi" name="mfa_code" inputMode="numeric" autoComplete="one-time-code" maxLength={6} required disabled={busy} error={fieldErrors.mfa_code} />
      <FieldError>{error}</FieldError>
      <Button type="submit" disabled={busy}>{busy ? "Memverifikasi…" : "Masuk"}</Button>
    </form>
    <div className="login-foot"><Link href="/login">Kembali Ke Login Perusahaan</Link></div>
  </div>;
}
