"use client";
import { Activity, FileBarChart2, FileSpreadsheet, HardDrive, ShieldCheck } from "lucide-react";
import type { ReportTemplate } from "./types";

const details: Record<string, {description:string; icon:typeof Activity}> = {
  EXECUTIVE_SUMMARY: {description:"Ringkasan operasional dan tren harian.", icon:FileBarChart2},
  ASSET_UTILIZATION: {description:"Inventaris server dan status perangkat.", icon:HardDrive},
  TICKET_SLA: {description:"Kepatuhan SLA tiket yang diselesaikan.", icon:Activity},
  SECURITY_AUDIT: {description:"Aktivitas audit dan status tindakan.", icon:ShieldCheck},
  DATA_EXPORT: {description:"Data ringkasan harian dan biaya bulanan.", icon:FileSpreadsheet},
};

export function ReportTemplateGrid({templates, onSelect}:{templates:ReportTemplate[];onSelect:(template:ReportTemplate)=>void}) {
  if (!templates.length) return <p className="rounded-xl border p-6 text-slate-500">Belum ada template laporan aktif.</p>;
  return <div className="grid gap-4 md:grid-cols-2 xl:grid-cols-3">
    {templates.map(template => {
      const info = details[template.code] ?? {description:"Laporan perusahaan.",icon:FileBarChart2};
      const Icon = info.icon;
      return <article key={template.template_id} className="flex min-h-52 flex-col rounded-xl border bg-white p-5 shadow-sm dark:bg-slate-900">
        <div className="flex items-start justify-between"><div className="rounded-lg bg-blue-50 p-3 text-blue-700 dark:bg-blue-950 dark:text-blue-300"><Icon size={22}/></div><span className="rounded-full bg-slate-100 px-2 py-1 text-xs font-semibold text-slate-700">{template.format_type}</span></div>
        <h2 className="mt-4 font-semibold normal-case">{template.name}</h2><p className="mt-1 flex-1 text-sm text-slate-500">{info.description}</p>
        <button onClick={()=>onSelect(template)} className="mt-5 self-start rounded-lg border border-blue-700 px-3 py-2 text-sm font-medium text-blue-700 hover:bg-blue-50">Generate Report</button>
      </article>;
    })}
  </div>;
}
