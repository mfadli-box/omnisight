"use client";
import { useCallback, useEffect, useState } from "react";
import * as Tabs from "@radix-ui/react-tabs";
import { apiClient } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import { GenerateReportModal } from "@/features/reports/GenerateReportModal";
import { ReportTemplateGrid } from "@/features/reports/ReportTemplateGrid";
import { ReportJobListTable } from "@/features/reports/ReportJobListTable";
import { SummaryMetricsPanel } from "@/features/reports/SummaryMetricsPanel";
import type { DailySummary, MonthlySummary, ReportJob, ReportPage, ReportTemplate } from "@/features/reports/types";

export default function ReportsPage() {
  const company=useCompanyStore(state=>state.currentCompanyId);
  return <ReportsContent key={company ?? "none"} company={company}/>;
}
function ReportsContent({company}:{company:string|null}) {
  const [templates,setTemplates]=useState<ReportTemplate[]>([]);
  const [jobs,setJobs]=useState<ReportJob[]>([]);
  const [daily,setDaily]=useState<DailySummary[]>([]);
  const [monthly,setMonthly]=useState<MonthlySummary[]>([]);
  const [selected,setSelected]=useState<ReportTemplate|null>(null);
  const [error,setError]=useState("");
  const [loading,setLoading]=useState(false);
  const [revision,setRevision]=useState(0);

  const loadJobs=useCallback(async(signal:AbortSignal)=>{
    if(!company)return;
    const rows:ReportJob[]=[];
    for(let page=1;;page++){
      const result=await apiClient<ReportPage>(`reports/jobs?page=${page}&page_size=100`,{signal,headers:{"X-Company-ID":company}});
      rows.push(...result.items);
      if(!result.items.length||rows.length>=result.total)break;
    }
    if(!signal.aborted)setJobs(rows);
  },[company]);

  useEffect(()=>{
    if(!company)return;
    const controller=new AbortController();
    async function load(){
      setLoading(true);
      const headers={"X-Company-ID":company!};
      const results=await Promise.allSettled([
        apiClient<ReportTemplate[]>("reports/templates",{signal:controller.signal,headers}),
        loadJobs(controller.signal),
        apiClient<DailySummary[]>("reports/summaries/daily",{signal:controller.signal,headers}),
        apiClient<MonthlySummary[]>("reports/summaries/monthly",{signal:controller.signal,headers}),
      ]);
      if(controller.signal.aborted)return;
      if(results[0].status==="fulfilled")setTemplates(results[0].value);
      if(results[2].status==="fulfilled")setDaily(results[2].value);
      if(results[3].status==="fulfilled")setMonthly(results[3].value);
      setError(results.some(result=>result.status==="rejected")?"Sebagian data laporan tidak tersedia. Periksa akses perusahaan dan layanan.":"");
      setLoading(false);
    }
    void load();
    return ()=>controller.abort();
  },[company,loadJobs,revision]);

  useEffect(()=>{
    if(!company)return;
    const controller=new AbortController();
    const timer=window.setInterval(()=>{void loadJobs(controller.signal).catch(()=>{if(!controller.signal.aborted)setError("Status laporan gagal diperbarui.");});},5000);
    return ()=>{controller.abort();window.clearInterval(timer);};
  },[company,loadJobs]);

  const now=new Date();
  const generated=jobs.filter(job=>{const date=new Date(job.created_at);return date.getUTCMonth()===now.getUTCMonth()&&date.getUTCFullYear()===now.getUTCFullYear();}).length;
  const active=jobs.filter(job=>job.status==="QUEUED"||job.status==="RUNNING").length;

  return <main className="space-y-6">
    <header><p className="text-sm font-medium text-blue-700">REPORTING & ANALYTICS</p><h1 className="text-3xl font-bold">Pusat laporan</h1><p className="mt-1 text-slate-500">Buat laporan dan pantau ringkasan operasional perusahaan.</p></header>
    {!company&&<p>Pilih perusahaan untuk melihat laporan.</p>}
    {error&&<p role="alert" className="rounded-lg bg-red-50 p-3 text-red-700">{error}</p>}
    {loading&&<p role="status">Memuat laporan…</p>}
    <div className="grid gap-4 sm:grid-cols-3">
      {[["Laporan selesai",jobs.filter(job=>job.status==="COMPLETED").length],["Generasi bulan ini",generated],["Dalam antrean",active]].map(([label,value])=><div key={label} className="rounded-xl border p-5"><p className="text-sm text-slate-500">{label}</p><p className="mt-2 text-3xl font-semibold">{value}</p></div>)}
    </div>
    <Tabs.Root defaultValue="templates"><Tabs.List aria-label="Navigasi laporan" className="flex flex-wrap gap-2 border-b pb-3">{[["templates","Report Templates"],["history","Report Generation History"],["summary","Executive Summaries"]].map(([value,label])=><Tabs.Trigger key={value} value={value} className="rounded-lg px-3 py-2 text-sm font-medium data-[state=active]:bg-blue-700 data-[state=active]:text-white">{label}</Tabs.Trigger>)}</Tabs.List>
      <Tabs.Content value="templates" className="mt-5"><ReportTemplateGrid templates={templates} onSelect={setSelected}/></Tabs.Content>
      <Tabs.Content value="history" className="mt-5">{company&&<ReportJobListTable jobs={jobs} templates={templates} company={company}/>}</Tabs.Content>
      <Tabs.Content value="summary" className="mt-5"><SummaryMetricsPanel daily={daily} monthly={monthly}/></Tabs.Content>
    </Tabs.Root>
    {selected&&company&&<GenerateReportModal template={selected} company={company} close={()=>setSelected(null)} created={()=>setRevision(value=>value+1)}/>}
  </main>;
}
