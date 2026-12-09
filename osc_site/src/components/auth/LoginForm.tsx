"use client";

import { useEffect, useState } from "react";
import { Controller, useForm, useWatch } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { Eye, EyeOff, LoaderCircle } from "lucide-react";
import { useRouter } from "next/navigation";
import { SearchableCombobox, type Option } from "@/components/ui/searchable-combobox";
import { loginSchema, mfaSchema, type LoginValues, type MfaValues } from "@/lib/validations/auth";
import { useCompanyStore } from "@/store/useCompanyStore";
import { FallbackNoticeBanner } from "./FallbackNoticeBanner";

type AuthResponse = { status?: string; fallback_notice?: boolean; mfa_required?: boolean };
type Mode = "login" | "recovery" | "mfa" | "complete";

export function LoginForm({ companies, initialCompany = "", destination = "/dashboard" }: { companies: Option[]; initialCompany?: string; destination?: "/dashboard" | "/gateway/mcp" | "/gateway/nginx" | "/telemetry" | "/settings/users" | "/settings/roles" | "/settings/companies" | "/settings/areas" | "/settings/audit-trail" | "/cmdb/stores" }) {
  const router = useRouter();
  const destinationLabel = destination === "/gateway/nginx" ? "Nginx Reverse Proxy" : destination === "/cmdb/stores" ? "aset toko" : destination === "/settings/companies" ? "manajemen perusahaan" : destination === "/settings/audit-trail" ? "audit trail" : destination === "/settings/areas" ? "manajemen area" : destination === "/settings/roles" ? "peran dan izin" : destination === "/settings/users" ? "manajemen pengguna" : destination === "/telemetry" ? "telemetri" : "dashboard";
  const setCompany = useCompanyStore((state) => state.setCompanyId);
  const [mode, setMode] = useState<Mode>("login");
  const [notice, setNotice] = useState(false);
  const [showPassword, setShowPassword] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const login = useForm<LoginValues>({ resolver: zodResolver(loginSchema), defaultValues: { company_id: initialCompany, username: "", password: "", recovery_password: "" } });
  const mfa = useForm<MfaValues>({ resolver: zodResolver(mfaSchema), defaultValues: { code: "" } });
  const companyId = useWatch({ control: login.control, name: "company_id" });
  useEffect(() => {
    if (mode !== "complete") return;
    const timer = setTimeout(() => {
      setCompany(companyId);
      router.replace(destination);
      router.refresh();
    }, 5000);
    return () => clearTimeout(timer);
  }, [mode, companyId, setCompany, router, destination]);

  function complete() {
    setCompany(login.getValues("company_id"));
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
      if (data.status === "recovery_required") {
        setMode("recovery");
      } else if (data.status === "mfa_required" || data.mfa_required === true) {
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
    if (!companies.some((company) => company.id === values.company_id)) {
      login.setError("company_id", { message: "Pilih perusahaan yang tersedia." });
      return;
    }
    if (mode === "recovery" && !values.recovery_password) {
      login.setError("recovery_password", { message: "Masukkan kata sandi pemulihan." });
      return;
    }
    await request("login", { companyId: values.company_id, username: values.username.trim(), password: values.password, recoveryPassword: values.recovery_password });
  }

  return <div className="login-card"><div className="eyebrow">SELAMAT DATANG</div><h2>{mode === "mfa" ? "Verifikasi akun" : mode === "complete" ? "Autentikasi berhasil" : "Masuk ke OmniSight"}</h2>
    <p>{mode === "mfa" ? "Masukkan kode dari aplikasi autentikator Anda." : mode === "complete" ? `Anda akan diarahkan ke ${destinationLabel} dalam beberapa detik.` : "Gunakan akun perusahaan Anda untuk melanjutkan."}</p>
    {!companies.length && <div className="notice">Daftar perusahaan belum dikonfigurasi.</div>}
    {notice && <FallbackNoticeBanner />}
    {error && <div className="error" role="alert">{error}</div>}
    {mode === "complete" ? <button className="login-submit login-continue" onClick={complete}>Lanjut ke {destinationLabel} <span>→</span></button> : mode === "mfa" ? <form onSubmit={mfa.handleSubmit((values) => request("mfa", values))} noValidate>
      <label>Kode autentikasi<input {...mfa.register("code")} inputMode="numeric" autoComplete="one-time-code" maxLength={6} aria-invalid={!!mfa.formState.errors.code} /></label>
      {mfa.formState.errors.code && <p className="field-error" role="alert">{mfa.formState.errors.code.message}</p>}
      <button className="login-submit" disabled={busy}>{busy ? <><LoaderCircle className="spin" size={17} /> Memverifikasi…</> : "Verifikasi kode"}</button>
    </form> : <form onSubmit={login.handleSubmit(submitLogin)} noValidate>
      <Controller name="company_id" control={login.control} render={({ field }) => <SearchableCombobox label="Perusahaan" options={companies} value={field.value} onChange={field.onChange} />} />
      {login.formState.errors.company_id && <p className="field-error" role="alert">{login.formState.errors.company_id.message}</p>}
      <label>Nama pengguna<input {...login.register("username")} autoComplete="username" aria-invalid={!!login.formState.errors.username} /></label>
      {login.formState.errors.username && <p className="field-error" role="alert">{login.formState.errors.username.message}</p>}
      <label>Kata sandi<span className="password-field"><input {...login.register("password")} type={showPassword ? "text" : "password"} autoComplete="current-password" aria-invalid={!!login.formState.errors.password} /><button type="button" aria-label={showPassword ? "Sembunyikan kata sandi" : "Tampilkan kata sandi"} aria-pressed={showPassword} onClick={() => setShowPassword(!showPassword)}>{showPassword ? <EyeOff size={18} /> : <Eye size={18} />}</button></span></label>
      {login.formState.errors.password && <p className="field-error" role="alert">{login.formState.errors.password.message}</p>}
      {mode === "recovery" && <><label>Kata sandi pemulihan<input {...login.register("recovery_password")} type="password" autoComplete="off" aria-invalid={!!login.formState.errors.recovery_password} /></label>{login.formState.errors.recovery_password && <p className="field-error" role="alert">{login.formState.errors.recovery_password.message}</p>}</>}
      <button className="login-submit" disabled={busy || !companies.length}>{busy ? <><LoaderCircle className="spin" size={17} /> Memproses…</> : <>Lanjutkan <span>→</span></>}</button>
    </form>}
    <div className="login-foot">Akses aman untuk tim operasional</div>
  </div>;
}
