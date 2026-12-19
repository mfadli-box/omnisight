"use client";

import { useEffect, useState } from "react";
import { saveAs } from "file-saver";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { SettingsDialog } from "@/features/settings/SettingsUi";
import { apiClient } from "@/lib/api-client";
import type { AgentPermissions, TelemetryData } from "./telemetry-types";

type Server = { server_id: string; hostname: string; ip_address: string };
type Agent = TelemetryData["agents"][number];

export function AgentCredentials({ companyId, selected, refresh, permissions }: {
  companyId: string; selected?: Agent; permissions: AgentPermissions; refresh: () => void;
}) {
  const [target, setTarget] = useState<Agent | "new">();
  const [notice, setNotice] = useState("");
  const [revoking, setRevoking] = useState<string>();
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  async function revoke() {
    if (!revoking || busy) return;
    setBusy(true);
    setFailed(false);
    try {
      await apiClient(`telemetry/agents/${encodeURIComponent(revoking)}`, {
        method: "DELETE", headers: { "X-Company-ID": companyId },
      });
      setNotice(`Kredensial ${revoking} dinonaktifkan.`);
      setRevoking(undefined);
      refresh();
    } catch { setFailed(true); } finally { setBusy(false); }
  }
  return <div className="flex flex-wrap items-center gap-2">
    {permissions.can_create && <Button onClick={() => { setNotice(""); setTarget("new"); }}>Daftarkan Agen</Button>}
    {permissions.can_update && selected?.server_id && <Button variant="outline"
      onClick={() => { setNotice(""); setTarget(selected); }}>{selected.credential_active === false ? "Aktifkan Kembali" : "Rotasi Kunci"}</Button>}
    {permissions.can_delete && selected?.credential_active && <Button variant="outline"
      onClick={() => { setNotice(""); setFailed(false); setRevoking(selected.agent_id); }}>Nonaktifkan Agen</Button>}
    {revoking && <SettingsDialog title="Nonaktifkan Agen" busy={busy} close={() => setRevoking(undefined)}
      description={`Server akan langsung menolak kunci ${revoking}. Layanan lokal tetap berjalan. Aktivasi kembali memerlukan kunci baru.`}>
      {failed && <p role="alert">Gagal menonaktifkan agen. Periksa izin dan status agen.</p>}
      <Button variant="destructive" disabled={busy} onClick={revoke}>Cabut Kredensial</Button>
    </SettingsDialog>}
    {notice && <p role="status">{notice}</p>}
    {target && <CredentialDialog companyId={companyId} agent={target === "new" ? undefined : target}
      close={() => setTarget(undefined)} saved={(id) => {
        setTarget(undefined);
        setNotice(`Unduhan hmac_key untuk ${id} dimulai. Simpan di lokasi terlindungi.`);
        refresh();
      }} />}
  </div>;
}

function CredentialDialog({ companyId, agent, close, saved }: {
  companyId: string; agent?: Agent; close: () => void; saved: (id: string) => void;
}) {
  const [servers, setServers] = useState<Server[]>();
  const [serverId, setServerId] = useState(agent?.server_id ?? "");
  const [id, setId] = useState(agent?.agent_id ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const invalid = !!id && !/^[a-zA-Z0-9_-]{1,128}$/.test(id);
  useEffect(() => {
    const controller = new AbortController();
    apiClient<Server[]>("cmdb/servers", { signal: controller.signal, headers: { "X-Company-ID": companyId } })
      .then(setServers).catch(() => {
        if (!controller.signal.aborted) setError("Daftar server gagal dimuat. Periksa izin inventaris server.");
      });
    return () => controller.abort();
  }, [companyId]);

  const server = servers?.find((s) => s.server_id === serverId);
  async function submit() {
    if (!server || busy || !id || invalid) return;
    setBusy(true);
    setError("");
    try {
      const path = agent ? "/" + encodeURIComponent(id) + "/rotate" : "";
      const response = await fetch("/api/proxy/telemetry/agents" + path, {
        method: "POST", cache: "no-store", redirect: "error",
        headers: { "Content-Type": "application/json", "X-Company-ID": companyId },
        body: JSON.stringify({ server_id: serverId, agent_id: agent ? undefined : id }),
      });
      if (!response.ok) {
        setError(response.status === 409 ? "ID agen atau server sudah terdaftar." :
          response.status === 403 ? "Periksa izin MS01 dan perusahaan aktif." : "Penerbitan gagal. Periksa status agen.");
        return;
      }
      const file = await response.blob();
      if (file.type !== "application/octet-stream" || file.size !== 64) throw new Error();
      saveAs(file, "hmac_key");
      saved(id);
    } catch {
      setError("Unduhan gagal. Periksa status agen dan rotasi kunci jika sudah diterbitkan.");
    } finally { setBusy(false); }
  }

  return <SettingsDialog title={agent ? "Rotasi Kunci" : "Daftarkan Agen"} close={close} busy={busy}
    description={agent ? "Kunci lama langsung dinonaktifkan. Ganti berkas pada agen setelah mengunduh." :
      "Pilih server perusahaan aktif. Berkas hmac_key hanya tersedia saat diterbitkan."}>
    <div className="grid gap-4">
      <SearchableCombobox label="Server" value={serverId} onChange={setServerId}
        disabled={busy || !!agent || !servers} emptyLabel={servers ? "Pilih Server" : "Memuat Server…"}
        options={(servers ?? []).map(s => ({ id: s.server_id, name: s.hostname === s.ip_address ? s.hostname : s.hostname + " · " + s.ip_address }))} />
      {servers && (!servers.length || (agent && !server)) && <p role="alert">Server belum tersedia di inventaris.</p>}
      <Field>
        <FieldLabel htmlFor="credential-id">ID Agen</FieldLabel>
        <Input id="credential-id" value={id} disabled={busy || !!agent} maxLength={128}
          onChange={e => setId(e.target.value)} aria-invalid={invalid} aria-describedby={invalid ? "credential-error" : undefined} />
        {invalid && <FieldError id="credential-error">Gunakan huruf ASCII, angka, garis bawah atau tanda hubung.</FieldError>}
      </Field>
      {error && <p role="alert">{error}</p>}
      <Button disabled={!server || !id || invalid || busy} onClick={submit}>
        {agent ? "Rotasi Dan Unduh Kunci" : "Daftarkan Dan Unduh Kunci"}
      </Button>
    </div>
  </SettingsDialog>;
}
