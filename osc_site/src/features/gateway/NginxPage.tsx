"use client";

import { Button } from "@/components/ui/button";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import { useState } from "react";
import * as Tabs from "@radix-ui/react-tabs";
import { CircleCheck, Plus, RefreshCw } from "lucide-react";
import { Card } from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { SettingsDialog, SettingsError, SettingsSkeleton, SettingsToast, useSettingsNotice } from "@/features/settings/SettingsUi";
import { useSettingsResource } from "@/features/settings/useSettingsResource";
import styles from "@/features/settings/settings.module.css";
import { nginxStatusSchema, proxyHostPageSchema, type ProxyHost } from "@/features/gateway/nginx-schema";
import { useCompanyStore } from "@/store/useCompanyStore";
import type { Company } from "@/types/company";
import { nginxError, nginxPath, nginxRequest } from "./nginx-api";
import { ProxyHostDialog } from "./ProxyHostDialog";
import { SslManagerDialog } from "./SslManagerDialog";
import { ProxyHostTable, type HostTab } from "./ProxyHostTable";
import { BlacklistArchives } from "./BlacklistArchives";

const batchSize = 100;
type Dialog = { kind: "create" } | { kind: "edit" | "ssl" | "delete"; host: ProxyHost };

function Workspace({ company }: { company: Company }) {
  const [page, setPage] = useState(1);
  const [tab, setTab] = useState("hosts");
  const [dialog, setDialog] = useState<Dialog>();
  const [pending, setPending] = useState<"test" | "reload" | "delete">();
  const [deleteError, setDeleteError] = useState("");
  const [engine, setEngine] = useState("Belum diperiksa");
  const notices = useSettingsNotice();
  const hosts = useSettingsResource(company.id, `${nginxPath}/hosts?page=${page}&page_size=${batchSize}`, proxyHostPageSchema.parse);
  const data = hosts.data;
  const rows = data?.items ?? [];
  const safe = rows.every((host) => host.company_id === company.id);

  function saved(message: string) {
    hosts.refresh();
    setDialog(undefined);
    notices.setNotice({ message });
  }

  async function control(action: "test" | "reload") {
    setPending(action);
    try {
      const result = nginxStatusSchema.parse(await nginxRequest(company.id, action === "test" ? "test-config" : "reload", "POST"));
      if (!result.config_valid || (action === "reload" && !result.reload_requested)) throw new Error("engine");
      const message = action === "test" ? "Konfigurasi valid." : "Konfigurasi valid. Sinyal reload dikirim ke Nginx.";
      setEngine(action === "test" ? "Konfigurasi valid" : "Reload diminta");
      notices.setNotice({ message });
    } catch (error) {
      setEngine("Pemeriksaan gagal");
      notices.setNotice({ message: nginxError(error, "engine"), error: true });
    } finally {
      setPending(undefined);
    }
  }

  async function remove(event: React.FormEvent<HTMLFormElement>, host: ProxyHost) {
    event.preventDefault();
    setPending("delete");
    setDeleteError("");
    try {
      await nginxRequest(company.id, `hosts/${host.host_id}`, "DELETE");
      if (page > 1 && rows.length === 1) setPage(page - 1);
      saved("Proxy host berhasil dihapus.");
    } catch (error) {
      setDeleteError(nginxError(error, "host"));
    } finally {
      setPending(undefined);
    }
  }

  return <section className={`${styles.directory} grid-cols-1`}>
    <header className="studio-section-heading studio-dashboard-heading">
      <div><h1>Nginx Reverse Proxy</h1><p>{company.name}</p></div>
      <Button type="button" disabled={!data || !safe || !!pending} onClick={() => setDialog({ kind: "create" })}><Plus size={17} />Tambah host</Button>
    </header>

    <Card className="flex flex-wrap items-center justify-between gap-4 border-[var(--border)] bg-[var(--surface)] p-4">
      <div className="flex flex-wrap items-center gap-3"><h2 className="font-semibold">Nginx Engine</h2><Badge className="border border-[var(--border)]" aria-live="polite">{engine}</Badge></div>
      <div className="flex flex-wrap gap-2">
        <Button type="button" variant="outline" disabled={!!pending || !!dialog} onClick={() => void control("test")}><CircleCheck size={16} />{pending === "test" ? "Menguji…" : "Test Config"}</Button>
        <Button type="button" variant="outline" disabled={!!pending || !!dialog} onClick={() => void control("reload")}><RefreshCw size={16} />{pending === "reload" ? "Meminta reload…" : "Reload Nginx"}</Button>
      </div>
    </Card>

    <Tabs.Root value={tab} onValueChange={setTab} className="min-w-0">
      <Tabs.List className="mb-4 flex flex-wrap gap-2" aria-label="Konfigurasi reverse proxy">
        {([["hosts", "Proxy Hosts"], ["certificates", "SSL Certificates"], ["upstreams", "Upstreams"], ["archives", "Arsip Blacklist"]] as const).map(([value, label]) =>
          <Tabs.Trigger key={value} className="table-action data-[state=active]:bg-[var(--soft)] data-[state=active]:text-[var(--accent)]" value={value}>{label}</Tabs.Trigger>)}
      </Tabs.List>
      <div className={styles.tableCard}>
        {tab === "archives" ? <Tabs.Content value="archives"><BlacklistArchives company={company.id} /></Tabs.Content> : hosts.failed || !safe ? <SettingsError message={safe ? nginxError(hosts.error, "list") : "Daftar host tidak cocok dengan perusahaan aktif."} retry={hosts.refresh} />
          : !data ? <SettingsSkeleton /> : <>
            {(["hosts", "certificates", "upstreams"] as HostTab[]).map((tab) =>
              <Tabs.Content value={tab} key={tab}>
                <ProxyHostTable hosts={rows} tab={tab}
                  edit={(host) => setDialog({ kind: "edit", host })}
                  ssl={(host) => setDialog({ kind: "ssl", host })}
                  remove={(host) => { setDeleteError(""); setDialog({ kind: "delete", host }); }} />
              </Tabs.Content>)}
            {data.total > batchSize && <div className="mt-4 flex flex-wrap items-center gap-3">
              <Button type="button" variant="outline" disabled={page === 1} onClick={() => setPage(page - 1)}>Muat kelompok sebelumnya</Button>
              <span>Kelompok {page} dari {Math.ceil(data.total / batchSize)}</span>
              <Button type="button" variant="outline" disabled={page * batchSize >= data.total} onClick={() => setPage(page + 1)}>Muat kelompok berikutnya</Button>
            </div>}
          </>}
      </div>
    </Tabs.Root>

    {(dialog?.kind === "create" || dialog?.kind === "edit") && <ProxyHostDialog companyId={company.id} host={dialog.kind === "edit" ? dialog.host : undefined} close={() => setDialog(undefined)} saved={saved} />}
    {dialog?.kind === "ssl" && <SslManagerDialog companyId={company.id} host={dialog.host} close={() => setDialog(undefined)} saved={saved} />}
    {dialog?.kind === "delete" && <SettingsDialog title="Hapus proxy host" description={dialog.host.domain_name} busy={pending === "delete"} close={() => setDialog(undefined)}>
      <form className={styles.form} onSubmit={(event) => void remove(event, dialog.host)}>
        <p>Penghapusan host akan menghapus rute dan pool upstream terkait.</p>
        {deleteError && <p role="alert" className={styles.fieldError}>{deleteError}</p>}
        <div className={styles.formActions}>
          <Button type="button" variant="outline" disabled={pending === "delete"} onClick={() => setDialog(undefined)}>Batal</Button>
          <Button type="submit" disabled={pending === "delete"}>{pending === "delete" ? "Menghapus…" : "Hapus host"}</Button>
        </div>
      </form>
    </SettingsDialog>}
    {notices.notice && <SettingsToast notice={notices.notice} dismiss={notices.dismiss} />}
  </section>;
}

export function NginxPage() {
  const company = useWorkspaceCompany();
  const current = useCompanyStore((state) => state.currentCompanyId);
  return current === company.id ? <Workspace key={company.id} company={company} /> : <SettingsSkeleton />;
}
