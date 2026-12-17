"use client";

import { Textarea } from "@/components/ui/textarea";
import { Switch } from "@/components/ui/switch";
import { Field, FieldLabel, FieldError } from "@/components/ui/field";
import { NativeSelect } from "@/components/ui/native-select";
import { Checkbox } from "@/components/ui/checkbox";
import { useState } from "react";
import { Controller, useForm } from "react-hook-form";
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
  const { register, handleSubmit, control, formState: { errors, isSubmitting } } = useForm({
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
          <Field><FieldLabel htmlFor="nm-scheme">Skema</FieldLabel><NativeSelect id="nm-scheme" {...register("scheme")}><option value="http">HTTP</option><option value="https">HTTPS</option></NativeSelect></Field>
          <TextField id="nm-upstream" label="IP / hostname" placeholder="app.example.net" error={errors.hostname?.message} {...register("hostname")} />
          <TextField id="nm-port" label="Port" inputMode="numeric" placeholder="Default" error={errors.port?.message} {...register("port")} />
        </div>
        <TextField id="nm-path" label="Path upstream" placeholder="/" error={errors.path?.message} {...register("path")} />
        <Field data-invalid={!!errors.pool}>
          <FieldLabel htmlFor="nm-pool">Upstream cadangan</FieldLabel>
          <Textarea id="nm-pool" rows={3} placeholder="Satu URL per baris" aria-invalid={!!errors.pool}
            aria-describedby={errors.pool ? "nm-pool-error" : undefined} {...register("pool")} />
          <FieldError id="nm-pool-error">{errors.pool?.message}</FieldError>
        </Field>
        <Controller name="is_active" control={control} render={({ field }) =>
          <ActiveField ref={field.ref} checked={field.value} onCheckedChange={field.onChange} onBlur={field.onBlur} />} />
        <FieldLabel htmlFor="nm-tls" className={styles.switchField}>
          <span><strong>TLS</strong>{!host?.ssl_cert_path && <small>Ajukan sertifikat dari tab SSL Certificates.</small>}</span>
          {host?.ssl_cert_path
            ? <Controller name="ssl_enabled" control={control} render={({ field }) =>
                <Switch id="nm-tls" ref={field.ref} checked={field.value} onCheckedChange={field.onChange} onBlur={field.onBlur} />} />
            : <Switch id="nm-tls" disabled />}
        </FieldLabel>
        <div className="flex flex-wrap gap-4">
          <label><Checkbox disabled /> WebSockets</label>
          <label><Checkbox disabled /> Block Exploits</label>
          <p className="text-xs text-[var(--muted)]">Kedua opsi belum tersedia melalui API NM01.</p>
        </div>
      </fieldset>
      {error && <FieldError>{error}</FieldError>}
      <FormActions busy={isSubmitting} disabled={false} />
    </form>
  </SettingsDialog>;
}
