"use client";
import { Activity, Boxes, Server, ShieldCheck } from "lucide-react";
import { DataTable } from "@/components/ui/data-table";
import { ColumnDef } from "@tanstack/react-table";
type Row={name:string;category:string;status:string};
const columns:ColumnDef<Row,string>[]=[{accessorKey:"name",header:"Nama"},{accessorKey:"category",header:"Kategori"},{accessorKey:"status",header:"Status"}];
export function Dashboard(){return <><div className="page-heading"><div><div className="eyebrow">WORKSPACE OVERVIEW</div><h1>Selamat datang kembali</h1><p>Pantau lingkungan operasional Anda dalam satu tampilan.</p></div><div className="status-pill"><span/> Workspace aktif</div></div><div className="cards">{[{label:"Server",icon:Server},{label:"Container",icon:Boxes},{label:"Monitoring",icon:Activity},{label:"Keamanan",icon:ShieldCheck}].map(item=><div className="metric-card" key={item.label}><div className="metric-top"><span>{item.label}</span><item.icon size={19}/></div><strong>—</strong><small>Data belum tersedia</small></div>)}</div><section className="table-card"><div className="section-heading"><div><h2>Aktivitas terbaru</h2><p>Ringkasan aktivitas di lingkungan Anda.</p></div><span>LIVE OVERVIEW</span></div><DataTable columns={columns} data={[]} filename="aktivitas"/></section></>}
