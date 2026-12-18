"use client";

import { Button } from "@/components/ui/button";
import { Input, TextField } from "@/components/ui/input";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { useEffect, useState } from "react";
import { Controller, useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { Eye, EyeOff, LoaderCircle } from "lucide-react";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { loginSchema, mfaSchema, type LoginValues, type MfaValues } from "@/features/auth/schema";
import type { Company } from "@/types/company";
import { FallbackNoticeBanner } from "./FallbackNoticeBanner";
import { LoginCompanySelect } from "./LoginCompanySelect";

type AuthResponse = { status?: string; fallback_notice?: boolean; mfa_required?: boolean };
type Mode = "login" | "mfa" | "complete";

export function LoginForm({ companies, initialCompany = "", destination = "/dashboard" }: { companies: Company[]; initialCompany?: string; destination?: string }) {
  const router = useRouter();
  const destinationLabel = destination === "/gateway/nginx" ? "Nginx Reverse Proxy" : destination === "/cmdb/stores" ? "aset toko" : destination === "/settings/companies" ? "manajemen perusahaan" : destination === "/settings/audit-trail" ? "audit trail" : destination === "/settings/areas" ? "manajemen area" : destination === "/settings/roles" ? "peran dan izin" : destination === "/settings/users" ? "manajemen pengguna" : destination === "/telemetry" ? "telemetri" : "dashboard";
  const [mode, setMode] = useState<Mode>("login");
  const [notice, setNotice] = useState(false);
  const [showPassword, setShowPassword] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const login = useForm<LoginValues>({ resolver: zodResolver(loginSchema), defaultValues: { company: initialCompany ? `id:${initialCompany}` : "", username: "", password: "" } });
  const mfa = useForm<MfaValues>({ resolver: zodResolver(mfaSchema), defaultValues: { code: "" } });
  useEffect(() => {
    if (mode !== "complete") return;
    const timer = setTimeout(() => {
      router.replace(destination);
      router.refresh();
    }, 5000);
    return () => clearTimeout(timer);
  }, [mode, router, destination]);

  function complete() {
    router.replace(destination);
    router.refresh();
  }

  async function request(action: "login" | "mfa", payload: object) {
    setBusy(true);
    setError("");
    try {
      const response = await fetch(`/api/proxy/auth/${action}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(payload) });
      const data: AuthResponse = await response.json();
      if (!response.ok) {
        setError(response.status === 503 ? "Layanan autentikasi tidak dapat dihubungi. Silakan coba lagi." : "Autentikasi gagal. Periksa kembali data Anda.");
        return;
      }
      const fallback = data.fallback_notice === true;
      if (fallback) setNotice(true);
      if (data.status === "mfa_required" || data.mfa_required === true) {
        setMode("mfa");
      } else if (data.status === "authenticated") {
        if (fallback || notice) setMode("complete");
        else complete();
      } else {
        setError("Respons autentikasi tidak dikenali.");
      }
    } catch {
      setError("Layanan autentikasi tidak dapat dihubungi. Silakan coba lagi.");
    } finally {
      setBusy(false);
    }
  }

  async function submitLogin(values: LoginValues) {
    const tenant = values.company.startsWith("id:")
      ? { companyId: values.company.slice(3) }
      : { companyCode: values.company.slice(5) };
    await request("login", { ...tenant, username: values.username.trim(), password: values.password });
  }

  return <div className="login-card"><h1>{mode === "mfa" ? "Verifikasi akun" : mode === "complete" ? "Autentikasi berhasil" : "Masuk ke North Axis"}</h1>
    <p>{mode === "mfa" ? "Masukkan kode dari aplikasi autentikator Anda." : mode === "complete" ? `Anda akan diarahkan ke ${destinationLabel} dalam beberapa detik.` : "Gunakan akun perusahaan Anda untuk melanjutkan."}</p>
    {notice && <FallbackNoticeBanner />}
    {error && <FieldError>{error}</FieldError>}
    {mode === "complete" ? <Button className="login-submit login-continue" onClick={complete}>Lanjut ke {destinationLabel} <span>→</span></Button> : mode === "mfa" ? <form onSubmit={mfa.handleSubmit((values) => request("mfa", values))} noValidate>
      <TextField label="Kode Autentikasi" {...mfa.register("code")} inputMode="numeric" autoComplete="one-time-code" maxLength={6} error={mfa.formState.errors.code?.message} />
      <Button type="submit" className="login-submit" disabled={busy}>{busy ? <><LoaderCircle className="spin" size={17} /> Memverifikasi…</> : "Verifikasi kode"}</Button>
    </form> : <form onSubmit={login.handleSubmit(submitLogin)} noValidate>
      <Controller name="company" control={login.control} render={({ field, fieldState }) =>
        <LoginCompanySelect companies={companies} value={field.value} onChange={field.onChange}
          invalid={fieldState.invalid} triggerRef={field.ref} />} />
      <FieldError id="login-company-error">{login.formState.errors.company?.message}</FieldError>
      <TextField label="Nama Pengguna" {...login.register("username")} autoComplete="username" error={login.formState.errors.username?.message} />
      <Field data-invalid={!!login.formState.errors.password}>
        <FieldLabel htmlFor="login-password">Kata Sandi</FieldLabel>
        <span className="password-field">
          <Input id="login-password" {...login.register("password")} type={showPassword ? "text" : "password"}
            autoComplete="current-password" aria-invalid={!!login.formState.errors.password}
            aria-describedby={login.formState.errors.password ? "login-password-error" : undefined} />
          <Button variant="ghost" size="icon" aria-label={showPassword ? "Sembunyikan kata sandi" : "Tampilkan kata sandi"}
            aria-pressed={showPassword} onClick={() => setShowPassword(!showPassword)}>
            {showPassword ? <EyeOff size={18} /> : <Eye size={18} />}
          </Button>
        </span>
        <FieldError id="login-password-error">{login.formState.errors.password?.message}</FieldError>
      </Field>
      <Button type="submit" className="login-submit" disabled={busy}>{busy ? <><LoaderCircle className="spin" size={17} /> Memproses…</> : <>Lanjutkan <span>→</span></>}</Button>
    </form>}
    <div className="login-foot"><Link href="/platform/login">Masuk sebagai Admin Platform</Link></div>
  </div>;
}
