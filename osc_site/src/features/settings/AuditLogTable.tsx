"use client";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import { useEffect, useMemo, useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { apiClient } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import type { Company } from "@/types/company";
import { AuditFilterBar, type AuditFilters } from "./AuditFilterBar";
import { VisualDiffModal, type AuditDetail } from "./VisualDiffModal";
import { SettingsSkeleton, SettingsToast, useSettingsNotice } from "./SettingsUi";
import styles from "./settings.module.css";

type Row = { log_id: string; company_id: string; user_id: string | null; action_type: string; module_code: string; resource_id: string; ip_address: string | null; duration_ms: number | null; created_at: string };
type Page = { items: Row[]; total: number };
const initial: AuditFilters = { search: "", start: "", end: "", action: "", module: "" };

function Directory({ company }: { company: Company }) {
  const [filters, setFilters] = useState(initial);
  const [rows, setRows] = useState<Row[]>([]);
  const [loading, setLoading] = useState(true);
  const [updated, setUpdated] = useState<Date | null>(null);
  const [today, setToday] = useState<number | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [detail, setDetail] = useState<AuditDetail | null>(null);
  const [detailError, setDetailError] = useState(false);
  const notices = useSettingsNotice();
  const { setNotice } = notices;

  useEffect(() => {
    const abort = new AbortController();
    async function load() {
      setLoading(true);
      const params = new URLSearchParams({ limit: "100" });
      if (filters.start) params.set("start_date", filters.start);
      if (filters.end) params.set("end_date", filters.end);
      if (filters.action) params.set("action_type", filters.action);
      if (filters.module) params.set("module_code", filters.module);
      try {
        const result: Row[] = [];
        let page = 1, total = 0;
        do {
          params.set("page", String(page++));
          const data = await apiClient<Page>(`audit-trail?${params}`, { headers: { "X-Company-ID": company.id }, signal: abort.signal });
          if (!Array.isArray(data.items) || data.items.some(item => item.company_id !== company.id)) throw new Error("invalid response");
          result.push(...data.items); total = data.total;
          if (!data.items.length && result.length < total) throw new Error("incomplete response");
        } while (result.length < total);
        if (!abort.signal.aborted) { setRows(result); setUpdated(new Date()); }
      } catch { if (!abort.signal.aborted) { setRows([]); setNotice({ message: "Riwayat audit gagal dimuat.", error: true }); } }
      finally { if (!abort.signal.aborted) setLoading(false); }
    }
    void load(); return () => abort.abort();
  }, [company.id, filters.start, filters.end, filters.action, filters.module, setNotice]);
  useEffect(() => {
    const abort = new AbortController();
    const date = new Date().toISOString().slice(0,10);
    apiClient<Page>(`audit-trail?start_date=${date}&end_date=${date}&limit=1`, { headers: { "X-Company-ID": company.id }, signal: abort.signal }).then(data => setToday(data.total)).catch(() => { if (!abort.signal.aborted) setNotice({ message: "Statistik audit gagal dimuat.", error: true }); });
    return () => abort.abort();
  }, [company.id, setNotice]);
  useEffect(() => {
    if (!selected) return;
    const abort = new AbortController();
    apiClient<AuditDetail>(`audit-trail/${selected}`, { headers: { "X-Company-ID": company.id }, signal: abort.signal }).then(data => { if (!abort.signal.aborted) setDetail(data); }).catch(() => { if (!abort.signal.aborted) { setDetailError(true); setNotice({ message: "Detail audit gagal dimuat.", error: true }); } });
    return () => abort.abort();
  }, [selected, company.id, setNotice]);
  const visible = useMemo(() => rows.filter(row => `${row.user_id ?? ""} ${row.resource_id}`.toLowerCase().includes(filters.search.trim().toLowerCase())), [rows, filters.search]);
  const columns = useMemo<ColumnDef<Row>[]>(() => [
    { accessorKey: "created_at", header: "Tanggal / waktu", cell: ({ row }) => new Date(row.original.created_at).toLocaleString("id-ID") },
    { accessorKey: "user_id", header: "Pengguna", cell: ({ row }) => row.original.user_id ?? "Sistem" },
    { accessorKey: "resource_id", header: "Resource ID" },
    { accessorKey: "action_type", header: "Aksi", cell: ({ row }) => <span className={`rounded-full px-2 py-1 text-xs ${({ CREATE:"bg-green-100 text-green-800", UPDATE:"bg-blue-100 text-blue-800", DELETE:"bg-red-100 text-red-800", LOGIN:"bg-purple-100 text-purple-800", EXECUTE:"bg-amber-100 text-amber-800" } as Record<string,string>)[row.original.action_type] ?? ""}`}>{row.original.action_type}</span> },
    { accessorKey: "module_code", header: "Modul" }, { accessorKey: "ip_address", header: "Alamat IP" }, { accessorKey: "duration_ms", header: "Durasi (ms)" },
    { id: "detail", header: "Detail", enableSorting: false, enableColumnFilter: false, cell: ({ row }) => <button className="rounded border px-2" onClick={() => { setDetail(null); setDetailError(false); setSelected(row.original.log_id); }}>View Diff</button> },
  ], []);
  return <section className={styles.directory}><header className={styles.heading}><div><h1>Audit Trail</h1><p className={styles.scope}>{company.name} · Hari ini (UTC) {today ?? "—"} · Diperbarui {updated?.toLocaleString("id-ID") ?? "—"}</p></div></header><div className={styles.tableCard}><AuditFilterBar value={filters} onChange={setFilters} /><DataTable columns={columns} data={visible} filename="audit-trail" loading={loading} emptyMessage="Tidak ada riwayat audit." /></div><VisualDiffModal open={!!selected} detail={detail} error={detailError} close={() => setSelected(null)} />{notices.notice && <SettingsToast notice={notices.notice} dismiss={notices.dismiss} />}</section>;
}
export function AuditLogTable() {
  const company = useWorkspaceCompany();
  const active = useCompanyStore(state => state.currentCompanyId);
  return active === company.id ? <Directory key={company.id} company={company} /> : <SettingsSkeleton />;
}
