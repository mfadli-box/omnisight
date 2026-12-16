"use client";

import { useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { ActiveField, FormActions, SettingsDialog, TextField } from "@/features/settings/SettingsUi";
import styles from "@/features/settings/settings.module.css";
import { poolUrls, proxyHostFormSchema, proxyHostSchema, upstreamUrl, type ProxyHost, type ProxyHostForm } from "@/features/gateway/nginx-schema";
import { nginxError, nginxRequest } from "./nginx-api";

function defaults(host?: ProxyHost): ProxyHostForm {
  const url = host ? URL.parse(host.upstream_url) : null;
  return {
    domain_name: host?.domain_name ?? "",
    scheme: url?.protocol === "https:" ? "https" : "http",
    hostname: url?.hostname ?? "",
    port: url?.port ?? "",
    path: url?.pathname ?? "/",
    pool: host?.upstreams.join("\n") ?? "",
    ssl_enabled: host?.ssl_enabled ?? false,
    is_active: host?.is_active ?? true,
  };
}

export function ProxyHostDialog({ companyId, host, close, saved }: {
  companyId: string;
  host?: ProxyHost;
  close: () => void;
  saved: (message: string) => void;
}) {
  const [error, setError] = useState("");
  const { register, handleSubmit, formState: { errors, isSubmitting } } = useForm({
    resolver: zodResolver(proxyHostFormSchema),
    defaultValues: defaults(host),
  });
  const submit = handleSubmit(async (values) => {
    setError("");
    const common = { upstream_url: upstreamUrl(values), upstreams: poolUrls(values.pool), is_active: values.is_active };
    try {
      const result = proxyHostSchema.parse(await nginxRequest(companyId, host ? `hosts/${host.host_id}` : "hosts", host ? "PUT" : "POST",
        host ? { ...common, ssl_enabled: values.ssl_enabled } : { ...common, domain_name: values.domain_name }));
      if (result.company_id !== companyId) throw new Error("scope");
      saved(host ? "Perubahan host diterapkan." : "Host berhasil dibuat.");
    } catch (failure) {
      setError(nginxError(failure, "host"));
    }
  });

  return <SettingsDialog title={host ? "Edit proxy host" : "Tambah proxy host"} description="Domain dan upstream yang disetujui operator." busy={isSubmitting} close={close}>
    <form className={styles.form} noValidate onSubmit={submit}>
      <fieldset disabled={isSubmitting}>
        <TextField id="nm-domain" label="Nama domain" placeholder="proxy.example.net" readOnly={!!host} error={errors.domain_name?.message} {...register("domain_name")} />
        <div className="grid gap-3 sm:grid-cols-[6rem_minmax(0,1fr)_6rem]">
          <label className={styles.field}>Skema<select {...register("scheme")}><option value="http">HTTP</option><option value="https">HTTPS</option></select></label>
          <TextField id="nm-upstream" label="IP / hostname" placeholder="app.example.net" error={errors.hostname?.message} {...register("hostname")} />
          <TextField id="nm-port" label="Port" inputMode="numeric" placeholder="Default" error={errors.port?.message} {...register("port")} />
        </div>
        <TextField id="nm-path" label="Path upstream" placeholder="/" error={errors.path?.message} {...register("path")} />
        <label className={styles.field}>Upstream cadangan
          <textarea className="rounded-md border border-[var(--border)] bg-[var(--surface)] p-2 text-sm" rows={3} placeholder="Satu URL per baris" aria-invalid={!!errors.pool} {...register("pool")} />
          {errors.pool && <span className={styles.fieldError}>{errors.pool.message}</span>}
        </label>
        <ActiveField {...register("is_active")} />
        <label className={styles.switchField}><span><strong>TLS</strong>{!host?.ssl_cert_path && <small>Ajukan sertifikat dari tab SSL Certificates.</small>}</span>
          {host?.ssl_cert_path
            ? <input type="checkbox" role="switch" {...register("ssl_enabled")} />
            : <input type="checkbox" role="switch" disabled />}
        </label>
        <div className="flex flex-wrap gap-4">
          <label><input type="checkbox" disabled /> WebSockets</label>
          <label><input type="checkbox" disabled /> Block Exploits</label>
          <p className="text-xs text-[var(--muted)]">Kedua opsi belum tersedia melalui API NM01.</p>
        </div>
      </fieldset>
      {error && <p role="alert" className={styles.fieldError}>{error}</p>}
      <FormActions busy={isSubmitting} disabled={false} />
    </form>
  </SettingsDialog>;
}
