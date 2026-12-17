"use client";

import { Checkbox } from "@/components/ui/checkbox";
import { Button } from "@/components/ui/button";
import { useState } from "react";
import { SettingsDialog, TextField } from "@/features/settings/SettingsUi";
import styles from "@/features/settings/settings.module.css";
import { nginxCertificateSchema, type ProxyHost } from "@/features/gateway/nginx-schema";
import { nginxError, nginxRequest } from "./nginx-api";

export function SslManagerDialog({ companyId, host, close, saved }: {
  companyId: string;
  host: ProxyHost;
  close: () => void;
  saved: (message: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const renew = !!host.ssl_cert_path;

  async function issue() {
    setBusy(true);
    setError("");
    try {
      const certificate = nginxCertificateSchema.parse(await nginxRequest(companyId, `hosts/${host.host_id}/ssl`, "POST"));
      if (certificate.host_id !== host.host_id || !certificate.ssl_enabled) throw new Error("certificate");
      saved(renew ? "Certbot menyelesaikan pemeriksaan pembaruan. TLS aktif." : "Sertifikat diterbitkan dan TLS aktif.");
    } catch (failure) {
      setError(nginxError(failure, "ssl"));
    } finally {
      setBusy(false);
    }
  }

  return <SettingsDialog title="Kelola sertifikat" description={host.domain_name} busy={busy} close={close}>
    <div className={styles.form}>
      <TextField id="nm-email" label="Email Let's Encrypt" placeholder="Disetel oleh operator" readOnly />
      <label><Checkbox disabled /> Force Renewal</label>
      <p className="text-sm text-[var(--muted)]">Certbot memperbarui sertifikat sesuai jadwal kelayakannya. Domain harus dapat diakses melalui HTTP untuk validasi ACME.</p>
      {!host.is_active && <p role="status">Aktifkan proxy host terlebih dahulu.</p>}
      {error && <p role="alert" className={styles.fieldError}>{error}</p>}
      <div className={styles.formActions}>
        <Button type="button" variant="outline" onClick={close} disabled={busy}>Batal</Button>
        <Button type="button" onClick={issue} disabled={busy || !host.is_active}>
          {busy ? "Memproses sertifikat…" : renew ? "Periksa pembaruan" : "Terbitkan sertifikat"}
        </Button>
      </div>
    </div>
  </SettingsDialog>;
}
