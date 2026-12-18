"use client";

import { CellText } from "@/components/ui/data-table/CellText";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import { useMemo, useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { Pencil, Plus } from "lucide-react";
import { DataTable } from "@/components/ui/data-table/DataTable";
import { companyListSchema, settingsError, settingsOptionsSchema, type CompanyRecord } from "@/features/settings/schema";
import { useCompanyStore } from "@/store/useCompanyStore";
import type { Company } from "@/types/company";
import { CompanyFormDialog } from "./CompanyFormDialog";
import { SettingsError, SettingsSkeleton, SettingsToast, StatusBadge, useSettingsNotice } from "./SettingsUi";
import { useSettingsResource } from "./useSettingsResource";
import styles from "./settings.module.css";

const dates = new Intl.DateTimeFormat("id-ID", { dateStyle: "medium", timeZone: "Asia/Jakarta" });

function CompanyDirectory({ company }: { company: Company }) {
  const [dialog, setDialog] = useState<{ record: CompanyRecord | null } | null>(null);
  const notices = useSettingsNotice();
  const records = useSettingsResource(company.id, "companies?include_inactive=true", companyListSchema.parse);
  const options = useSettingsResource(company.id, "companies/options", settingsOptionsSchema.parse);
  const canUpdate = options.data?.can_update_company === true;

  const columns = useMemo<ColumnDef<CompanyRecord>[]>(() => [
    { accessorKey: "company_code", header: "Kode", cell: ({ row }) => <span className={styles.code}><CellText>{row.original.company_code}</CellText></span> },
    { accessorKey: "company_name", header: "Nama Perusahaan" },
    { accessorKey: "hris_link", header: "URL HRIS", cell: ({ row }) =>
      row.original.hris_link ? <span className={styles.url}><CellText>{row.original.hris_link}</CellText></span> : <span className={styles.muted}>—</span> },
    { id: "status", accessorFn: (row) => row.is_active ? "Aktif" : "Inaktif", header: "Status",
      cell: ({ row }) => <StatusBadge active={row.original.is_active} /> },
    { accessorKey: "created_at", header: "Dibuat", enableColumnFilter: false,
      cell: ({ row }) => <time dateTime={row.original.created_at}>{dates.format(new Date(row.original.created_at))}</time> },
    ...(canUpdate ? [{
      id: "actions", header: "Aksi", enableHiding: false,
      cell: ({ row }) => <Button type="button" size="icon" variant="outline" aria-label={`Edit ${row.original.company_code}`}
        title={`Edit ${row.original.company_code}`} onClick={() => setDialog({ record: row.original })}><Pencil size={16} /></Button>,
    } satisfies ColumnDef<CompanyRecord>] : []),
  ], [canUpdate]);

  function saved(record: CompanyRecord) {
    records.update((previous) => {
      const next = previous.filter((item) => item.company_id !== record.company_id);
      return [...next, record].sort((a, b) => a.company_code.localeCompare(b.company_code));
    });
    if (record.company_id === company.id) {
      const { companies, setCompanies } = useCompanyStore.getState();
      setCompanies(companies.map((entry) => entry.id === company.id ? { ...entry, name: record.company_name } : entry));
    }
    const ended = record.company_id === company.id && !record.is_active;
    notices.setNotice(ended ? {
      message: "Perusahaan dinonaktifkan. Sesi ini telah berakhir.",
      next: "/login?next=%2Fsettings%2Fcompanies",
    } : { message: dialog?.record ? "Perusahaan berhasil diperbarui." : "Perusahaan berhasil ditambahkan." });
    setDialog(null);
  }

  const failed = records.failed || options.failed;
  const loading = !records.data || !options.data;
  return <section className={styles.directory} aria-labelledby="companies-title">
    <header className="studio-section-heading studio-dashboard-heading">
      <div><h1 id="companies-title">Manajemen Perusahaan</h1><p>Kelola identitas perusahaan dan endpoint HRIS.</p></div>
      {options.data?.can_create_company && <Button type="button" onClick={() => setDialog({ record: null })}>
        <Plus size={18} aria-hidden="true" /> Tambah perusahaan
      </Button>}
    </header>
    <Card className={styles.tableCard} aria-busy={loading && !failed}>
      {failed ? <SettingsError message={settingsError(records.error ?? options.error, "company")} retry={() => { records.refresh(); options.refresh(); }} /> :
        records.data && options.data ? <DataTable columns={columns} data={records.data}
          filename="perusahaan" canExport={options.data.can_export} emptyMessage="Tidak ada perusahaan yang cocok." /> : <SettingsSkeleton />}
    </Card>
    {dialog && <CompanyFormDialog record={dialog.record} company={company} close={() => setDialog(null)} saved={saved}
      notifyError={(message) => notices.setNotice({ message, error: true })} />}
    {notices.notice && <SettingsToast notice={notices.notice} dismiss={notices.dismiss} />}
  </section>;
}

export function CompanyTable() {
  const company = useWorkspaceCompany();
  const activeCompany = useCompanyStore((state) => state.currentCompanyId);
  return activeCompany === company.id ? <CompanyDirectory key={company.id} company={company} /> : <SettingsSkeleton />;
}
