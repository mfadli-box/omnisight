"use client";
import { SearchableCombobox, Option } from "@/components/ui/searchable-combobox";
export type LocationOption = Option & { parentId: string };
export function LocationSelector({companies,areas,stores,companyId,areaId,storeId,onCompany,onArea,onStore}:{companies:Option[];areas:LocationOption[];stores:LocationOption[];companyId:string;areaId:string;storeId:string;onCompany:(id:string)=>void;onArea:(id:string)=>void;onStore:(id:string)=>void}) {
 return <div className="location-selector"><SearchableCombobox label="Perusahaan" options={companies} value={companyId} onChange={id=>{onCompany(id);onArea("");onStore("");}}/><SearchableCombobox label="Area" options={areas.filter(a=>a.parentId===companyId)} value={areaId} onChange={id=>{onArea(id);onStore("");}}/><SearchableCombobox label="Store" options={stores.filter(s=>s.parentId===areaId)} value={storeId} onChange={onStore}/></div>;
}
