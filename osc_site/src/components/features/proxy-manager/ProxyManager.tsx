"use client";

import { useEffect, useState } from "react";
import { useForm } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTenant } from "@/context/TenantContext";
import { listHosts, renewCertificate, saveHost } from "@/services/vhosts";
import { vhostInput, type Vhost, type VhostInput } from "@/validations/vhost.schema";

const defaults: VhostInput = { domain_name: "", forward_host: "", forward_port: 8080, ssl_forced: true, hsts_enabled: true };
const statusLabels = { VALID: "Valid", PENDING: "Menunggu penerbitan", EXPIRING: "Segera kedaluwarsa",
  EXPIRED: "Kedaluwarsa", REVOKED: "Dicabut", FAILED: "Gagal" };

type Permissions = { can_create: boolean; can_update: boolean; can_execute: boolean };

function CompanyManager({ company, permissions }: { company: string; permissions: Permissions }) {
  const [hosts, setHosts] = useState<Vhost[] | null>(null);
  const [revision, refresh] = useState(0);
  const [loadError, setLoadError] = useState("");
  const [notice, setNotice] = useState("");
  const [actionError, setActionError] = useState("");
  const [editing, setEditing] = useState<Vhost>();
  const [renewing, setRenewing] = useState<string>();
  const { register, handleSubmit, reset, formState: { errors, isSubmitting } } = useForm<VhostInput>({
    defaultValues: defaults, resolver: zodResolver(vhostInput),
  });
  const busy = isSubmitting || !!renewing;
  useEffect(() => {
    const controller = new AbortController();
    setLoadError("");
    setHosts(null);
    listHosts(company, controller.signal).then(items => {
      if (!controller.signal.aborted) setHosts(items);
    }).catch(error => {
      if (!controller.signal.aborted) setLoadError(error instanceof Error && error.name === "Error" ? error.message : "Daftar virtual host gagal dimuat.");
    });
    return () => controller.abort();
  }, [company, revision]);

  function select(host?: Vhost) {
    setEditing(host);
    reset(host ? { domain_name: host.domain_name, forward_host: host.forward_host, forward_port: host.forward_port,
      ssl_forced: host.ssl_forced, hsts_enabled: host.hsts_enabled } : defaults);
    setActionError("");
    setNotice("");
  }

  async function save(input: VhostInput) {
    setActionError("");
    setNotice("");
    try {
      await saveHost(company, editing?.vhost_id, input);
      select();
      setNotice("Virtual host disimpan.");
      refresh(n => n + 1);
    } catch (error) {
      setActionError(error instanceof Error ? error.message : "Virtual host gagal disimpan.");
    }
  }

  async function renew(host: Vhost) {
    setRenewing(host.vhost_id);
    setActionError("");
    setNotice("");
    try {
      await renewCertificate(company, host.vhost_id);
      setNotice("Permintaan perpanjangan diterima untuk " + host.domain_name + ".");
      refresh(n => n + 1);
    } catch (error) {
      setActionError(error instanceof Error ? error.message : "Permintaan perpanjangan gagal.");
    } finally {
      setRenewing(undefined);
    }
  }

  return <>
    {(editing ? permissions.can_update : permissions.can_create) &&
      <form className="panel" onSubmit={handleSubmit(save)}>
      <fieldset disabled={busy} className="grid gap-4 sm:grid-cols-2">
        <legend className="mb-3 font-semibold">{editing ? "Edit " + editing.domain_name : "Buat virtual host"}</legend>
        <label>Domain<input id="vhost-domain" className="field" placeholder="app.example.com" required {...register("domain_name")} />
          {errors.domain_name && <span role="alert">Masukkan domain DNS dalam huruf kecil.</span>}</label>
        <label>Host atau IP upstream<input className="field" required {...register("forward_host")} />
          {errors.forward_host && <span role="alert">Masukkan alamat IP atau nama host yang valid.</span>}</label>
        <label>Port upstream<input className="field" type="number" min={1} max={65535} required {...register("forward_port", { valueAsNumber: true })} /></label>
        <div className="flex flex-wrap items-center gap-4">
          <label><input type="checkbox" {...register("ssl_forced")} /> Paksa HTTPS</label>
          <label><input type="checkbox" {...register("hsts_enabled")} /> Aktifkan HSTS</label>
        </div>
        <div className="flex gap-2">
          <button className="field w-auto" type="submit">{isSubmitting ? "Menyimpan…" : "Simpan"}</button>
          {editing && <button type="button" onClick={() => select()}>Batal</button>}
        </div>
      </fieldset>
    </form>}
    {notice && <p role="status">{notice}</p>}
    {actionError && <p role="alert">{actionError}</p>}
    <div className="flex items-center justify-between gap-2"><h2 className="font-semibold">Virtual host dan sertifikat</h2>
      <button className="field w-auto" disabled={busy} onClick={() => refresh(n => n + 1)}>Muat ulang</button></div>
    {loadError ? <p role="alert">{loadError}</p> : !hosts ? <p role="status">Memuat virtual host…</p> :
      hosts.length === 0 ? <p>Belum ada virtual host untuk perusahaan ini.</p> :
      <div className="grid gap-4 lg:grid-cols-2">{hosts.map(host => <article key={host.vhost_id} className="panel space-y-2">
        <h3 className="break-all font-semibold">{host.domain_name}</h3>
        <p>Upstream · {host.forward_host.includes(":") ? "[" + host.forward_host + "]" : host.forward_host}:{host.forward_port}</p>
        <p>Let's Encrypt · {host.certificate ? statusLabels[host.certificate.status] : "Belum ada sertifikat"}</p>
        {host.certificate?.valid_to && <p>Berlaku hingga <time dateTime={host.certificate.valid_to}>
          {new Date(host.certificate.valid_to).toLocaleString("id-ID")}</time></p>}
        <div className="flex flex-wrap gap-3">
          {permissions.can_update && <button className="field w-auto" disabled={busy} onClick={() => select(host)}>Edit</button>}
          {permissions.can_execute && <button className="field w-auto" disabled={busy} onClick={() => void renew(host)}>
            {renewing === host.vhost_id ? "Mengirim…" : "Renew Certificate"}</button>}
        </div>
      </article>)}</div>}
  </>;
}

export function ProxyManager() {
  const { data, busy, error } = useTenant();
  const permissions = data?.profile.permissions.find(row => row.sub_module_code === "NP01" && row.can_read);
  return <main className="space-y-4 p-4 md:p-6"><h1 className="text-2xl font-semibold">Nginx Proxy Manager</h1>
    {busy ? <p role="status">Memuat perusahaan…</p> : data && permissions ?
      <CompanyManager key={data.scope.company_id} company={data.scope.company_id} permissions={permissions} /> :
      <p role="alert">{error || (data ? "Anda tidak memiliki izin membaca virtual host." : "Perusahaan belum tersedia.")}</p>}
  </main>;
}
