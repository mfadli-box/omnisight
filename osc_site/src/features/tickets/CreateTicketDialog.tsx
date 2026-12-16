"use client";
import { useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { useForm } from "react-hook-form";
import { apiClient } from "@/lib/api-client";
type Form = {title:string;description:string;category:string;priority:string};
export function CreateTicketDialog({close,saved}:{close:()=>void;saved:()=>void}) {
  const [step,setStep]=useState(1); const [error,setError]=useState("");
  const {register,handleSubmit,trigger,formState:{isSubmitting}}=useForm<Form>({defaultValues:{category:"HARDWARE",priority:"MEDIUM"}});
  return <Dialog.Root open onOpenChange={open=>{if(!open&&!isSubmitting)close();}}><Dialog.Portal><Dialog.Overlay className="fixed inset-0 z-40 bg-black/50"/><Dialog.Content className="fixed left-1/2 top-1/2 z-50 w-[95%] max-w-xl -translate-x-1/2 -translate-y-1/2 rounded-xl bg-white p-6 text-slate-900 dark:bg-slate-900 dark:text-white"><Dialog.Title className="text-xl font-bold">Buat tiket baru</Dialog.Title><Dialog.Description className="my-2 text-sm text-slate-500">Langkah {step} dari 2</Dialog.Description>
    <form className="space-y-4" onSubmit={handleSubmit(async values=>{if(step===1){setStep(2);return;} try {setError("");await apiClient("tickets",{method:"POST",headers:{"Content-Type":"application/json"},body:JSON.stringify(values)});saved();close();} catch {setError("Tiket gagal dibuat. Periksa data dan izin Anda.");}})}>
      <div hidden={step!==1} className="space-y-4"><label className="block">Kategori<select className="mt-1 w-full rounded border bg-transparent p-2" {...register("category")}><option value="HARDWARE">Hardware</option><option value="SOFTWARE">Software</option><option value="NETWORK">Network</option><option value="ACCESS_REQUEST">Access Request</option></select></label><label className="block">Prioritas<select className="mt-1 w-full rounded border bg-transparent p-2" {...register("priority")}><option value="LOW">Low</option><option value="MEDIUM">Medium</option><option value="HIGH">High</option><option value="CRITICAL">Critical</option></select></label></div>
      <div hidden={step!==2} className="space-y-4"><label className="block">Judul<input className="mt-1 w-full rounded border bg-transparent p-2" maxLength={200} {...register("title",{required:true,validate:v=>!!v.trim()})}/></label><label className="block">Deskripsi<textarea className="mt-1 min-h-32 w-full rounded border bg-transparent p-2" maxLength={8000} {...register("description",{required:true,validate:v=>!!v.trim()})}/></label></div>
      {error && <p role="alert" className="text-red-700">{error}</p>}
      <div className="flex gap-3">{step===1 ? <button type="button" className="rounded bg-blue-700 px-4 py-2 text-white" onClick={async()=>{if(await trigger(["category","priority"]))setStep(2);}}>Lanjut</button> : <><button disabled={isSubmitting} className="rounded bg-blue-700 px-4 py-2 text-white">{isSubmitting?"Menyimpan…":"Buat tiket"}</button><button type="button" onClick={()=>setStep(1)}>Kembali</button></>}<Dialog.Close type="button">Batal</Dialog.Close></div>
    </form></Dialog.Content></Dialog.Portal></Dialog.Root>;
}
