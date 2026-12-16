"use client";
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { zodResolver } from "@hookform/resolvers/zod";
import { apiClient } from "@/lib/api-client";
import type { ReportTemplate } from "./types";

const schema = z.object({from:z.iso.date(),to:z.iso.date()}).refine(value => {
  const start=Date.parse(value.from+"T00:00:00Z");
  const end=Date.parse(value.to+"T00:00:00Z");
  const today=new Date().toISOString().slice(0,10);
  return end>=start && end-start<=365*86400000 && value.to<=today;
}, {message:"Pilih rentang hingga 366 hari yang tidak melewati hari ini.",path:["to"]});
type Form = z.infer<typeof schema>;

export function GenerateReportModal({template,company,close,created}:{template:ReportTemplate;company:string;close:()=>void;created:()=>void}) {
  const today=new Date();
  today.setUTCDate(today.getUTCDate()-1);
  const to=today.toISOString().slice(0,10);
  today.setUTCDate(today.getUTCDate()-29);
  const [step,setStep]=useState(1);
  const [error,setError]=useState("");
  const {register,handleSubmit,trigger,formState:{errors,isSubmitting}}=useForm<Form>({
    resolver:zodResolver(schema),defaultValues:{from:today.toISOString().slice(0,10),to},
  });
  return <Dialog.Root open onOpenChange={open=>{if(!open&&!isSubmitting)close();}}>
    <Dialog.Portal><Dialog.Overlay className="fixed inset-0 z-40 bg-black/50"/>
      <Dialog.Content className="fixed left-1/2 top-1/2 z-50 w-[95%] max-w-lg -translate-x-1/2 -translate-y-1/2 rounded-xl bg-white p-6 text-slate-900 shadow-xl dark:bg-slate-900 dark:text-white">
        <Dialog.Title className="text-xl font-semibold">Generate Report</Dialog.Title>
        <Dialog.Description className="mt-1 text-sm text-slate-500">{template.name}</Dialog.Description>
        <form className="mt-5 space-y-4" onSubmit={handleSubmit(async values=>{
          if(step===1){setStep(2);return;}
          setError("");
          try {
            await apiClient("reports/generate",{method:"POST",headers:{"Content-Type":"application/json","X-Company-ID":company},body:JSON.stringify({template_id:template.template_id,...values})});
            created();close();
          } catch {setError("Laporan gagal diminta. Periksa izin dan ketersediaan layanan.");}
        })}>
          {step===1 ? <div className="space-y-4">
            <label className="block text-sm font-medium">Tanggal mulai<input type="date" className="mt-1 block w-full rounded-lg border bg-transparent p-2" {...register("from")}/></label>
            <label className="block text-sm font-medium">Tanggal akhir<input type="date" className="mt-1 block w-full rounded-lg border bg-transparent p-2" {...register("to")}/></label>
            {(errors.from||errors.to)&&<p role="alert" className="text-sm text-red-700">{errors.to?.message ?? "Isi tanggal yang valid."}</p>}
            <fieldset><legend className="text-sm font-medium">Format output</legend><label className="mt-2 flex items-center gap-2"><input type="radio" checked readOnly/> {template.format_type === "PDF" ? "PDF Document" : "XLSX Spreadsheet"}</label></fieldset>
          </div> : <div className="rounded-lg bg-slate-50 p-4 text-sm dark:bg-slate-800"><p>Format {template.format_type}</p><p className="mt-2">Laporan akan disiapkan di latar belakang dan tersedia pada riwayat setelah selesai.</p></div>}
          {error&&<p role="alert" className="text-red-700">{error}</p>}
          <div className="flex flex-wrap gap-3">
            {step===1 ? <button type="button" onClick={async()=>{if(await trigger())setStep(2);}} className="rounded-lg bg-blue-700 px-4 py-2 text-white">Lanjut</button> : <><button disabled={isSubmitting} className="rounded-lg bg-blue-700 px-4 py-2 text-white disabled:opacity-50">{isSubmitting?"Mengirim…":"Generate Report"}</button><button type="button" onClick={()=>setStep(1)}>Kembali</button></>}
            <Dialog.Close type="button">Batal</Dialog.Close>
          </div>
        </form>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
