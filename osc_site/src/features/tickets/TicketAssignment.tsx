"use client";
import { useEffect, useState } from "react";
import { apiClient } from "@/lib/api-client";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import type { Ticket } from "./types";

export function TicketAssignment({ticket,onSaved}:{ticket:Ticket;onSaved:(ticket:Ticket)=>void}) {
  const [users,setUsers]=useState<{id:string;name:string}[]>([]);
  const [selected,setSelected]=useState(ticket.assignee_user_id ?? "");
  const [error,setError]=useState("");
  const [busy,setBusy]=useState(false);
  useEffect(()=>{
    const controller=new AbortController();
    async function load(){
      try {
        const users:{user_id:string;full_name:string;status:string}[]=[];
        for(let page=1;;page++){
          const result=await apiClient<{items:typeof users;total:number}>(`users?page=${page}&page_size=100`,{signal:controller.signal});
          users.push(...result.items);
          if(!result.items.length||users.length>=result.total)break;
        }
        if(!controller.signal.aborted)setUsers(users.filter(user=>user.status==="ACTIVE").map(user=>({id:user.user_id,name:user.full_name})));
      } catch {if(!controller.signal.aborted)setError("Daftar teknisi tidak tersedia. Izin melihat pengguna diperlukan.");}
    }
    void load();
    return ()=>controller.abort();
  },[]);
  return <div className="space-y-3"><SearchableCombobox label="Teknisi" options={users} value={selected} onChange={setSelected} emptyLabel="Belum ditugaskan"/>{error&&<p role="alert" className="text-red-700">{error}</p>}<button disabled={busy||ticket.status==="CLOSED"||users.length===0} className="rounded bg-blue-700 px-3 py-2 text-white disabled:opacity-50" onClick={async()=>{setBusy(true);setError("");try{const updated=await apiClient<Ticket>(`tickets/${ticket.ticket_id}/status`,{method:"PUT",headers:{"Content-Type":"application/json"},body:JSON.stringify({status:ticket.status,assignee_user_id:selected||null})});onSaved(updated);}catch{setError("Penugasan gagal. Periksa izin dan akses area teknisi.");}finally{setBusy(false);}}}>Simpan penugasan</button></div>;
}
