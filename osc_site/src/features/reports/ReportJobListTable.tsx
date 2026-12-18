"use client";
import { useState } from "react";
import type { ColumnDef } from "@tanstack/react-table";
import { Download } from "lucide-react";
import { CellText, DataTable } from "@/components/ui/data-table";
import type { ReportJob, ReportTemplate } from "./types";

export function ReportJobListTable({jobs,templates,company}:{jobs:ReportJob[];templates:ReportTemplate[];company:string}) {
  const [error,setError]=useState("");
  const [downloading,setDownloading]=useState<string|null>(null);
  const lookup=new Map(templates.map(template=>[template.template_id,template]));
  async function download(job:ReportJob) {
    setError("");setDownloading(job.job_id);
    try {
      const response=await fetch(`/api/proxy/reports/jobs/${job.job_id}/download`,{headers:{"X-Company-ID":company},cache:"no-store"});
      if(!response.ok)throw new Error("download");
      const blob=await response.blob();
      const objectUrl=URL.createObjectURL(blob);
      const anchor=document.createElement("a");
      anchor.href=objectUrl;
      anchor.download=`report-${job.job_id}.${lookup.get(job.template_id)?.format_type==="XLSX"?"xlsx":"pdf"}`;
      document.body.appendChild(anchor);anchor.click();anchor.remove();
      window.setTimeout(()=>URL.revokeObjectURL(objectUrl),1000);
    } catch {setError("Berkas gagal diunduh. Periksa izin ekspor dan status laporan.");}
    finally {setDownloading(null);}
  }
  const columns:ColumnDef<ReportJob>[]=[
    {id:"name",accessorFn:row=>lookup.get(row.template_id)?.name??"Template tidak tersedia",header:"Nama laporan"},
    {id:"requester",accessorFn:()=>"Anda",header:"Pemohon"},
    {id:"format",accessorFn:row=>lookup.get(row.template_id)?.format_type??"—",header:"Format"},
    {id:"period",accessorFn:row=>`${row.from_date} – ${row.to_date}`,header:"Rentang data"},
    {accessorKey:"status",header:"Status",cell:({row})=>{
      const job=row.original;
      const status={QUEUED:"Menunggu",RUNNING:"Diproses",COMPLETED:"Selesai",FAILED:"Gagal"}[job.status] ?? job.status;
      const error = job.status === "FAILED" ? job.error_message : null;
      const color = job.status === "FAILED" ? "bg-red-100 text-red-800"
        : job.status === "COMPLETED" ? "bg-emerald-100 text-emerald-800" : "bg-blue-100 text-blue-800";
      return <CellText formatted={<div className="flex items-center gap-2">
        <span className={`rounded-full px-2 py-1 text-xs font-semibold ${color}`}>{status}</span>
        {job.status === "RUNNING" && <progress aria-label="Laporan sedang diproses" className="w-24" />}
        {error && <span className="text-xs text-red-700">{error}</span>}
      </div>}>{error ? `${status} · ${error}` : status}</CellText>;
    }},
    {accessorKey:"completed_at",header:"Selesai",cell:({getValue})=>{const date=getValue<string|null>();return date?new Date(date).toLocaleString("id-ID"):"—";}},
    {id:"download",header:"Berkas",enableSorting:false,enableColumnFilter:false,cell:({row})=><button disabled={row.original.status!=="COMPLETED"||downloading!==null} onClick={()=>void download(row.original)} className="flex items-center gap-1 text-blue-700 disabled:opacity-40"><Download size={16}/> Unduh</button>},
  ];
  return <div>{error&&<p role="alert" className="mb-3 rounded bg-red-50 p-3 text-red-700">{error}</p>}<DataTable columns={columns} data={jobs} filename="riwayat-laporan"/></div>;
}
