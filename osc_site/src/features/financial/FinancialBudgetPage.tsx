"use client";
import { useCallback, useEffect, useState } from "react";
import { Plus } from "lucide-react";
import { apiClient } from "@/lib/api-client";
import { useCompanyStore } from "@/store/useCompanyStore";
import { CostSummaryCards } from "@/features/financial/CostSummaryCards";
import { AssetCostChart, type TrendPoint } from "@/features/financial/AssetCostChart";
import { DigisignRentalTable } from "@/features/financial/DigisignRentalTable";
import { ExpenseFormDialog } from "@/features/financial/ExpenseFormDialog";
import { monthBounds, units, money, type Asset, type Rental, type Summary, type Page } from "@/features/financial/types";

async function allPages<T>(path: string, signal: AbortSignal): Promise<T[]> {
  const items: T[] = [];
  for (let page = 1; ; page++) {
    const result = await apiClient<Page<T>>(`${path}${path.includes("?") ? "&" : "?"}page=${page}&page_size=100`, {signal});
    items.push(...result.items);
    if (!result.items.length || items.length >= result.total) return items;
  }
}

export default function FinancialBudgetPage() {
  const company = useCompanyStore(s => s.currentCompanyId);
  return <BudgetContent key={company ?? "none"} company={company}/>;
}

function BudgetContent({ company }: { company: string | null }) {
  const [assets, setAssets] = useState<Asset[]>([]);
  const [rentals, setRentals] = useState<Rental[]>([]);
  const [summary, setSummary] = useState<Summary | null>(null);
  const [previous, setPrevious] = useState<Summary | null>(null);
  const [historical, setHistorical] = useState<{month:string; assets:Asset[]}[]>([]);
  const [stores, setStores] = useState<{id:string; name:string}[]>([]);
  const [areas, setAreas] = useState<Record<string,string>>({});
  const [currency, setCurrency] = useState("IDR");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [dialog, setDialog] = useState(false);
  const [revision, setRevision] = useState(0);
  const load = useCallback(async (signal: AbortSignal) => {
    if (!company) return;
    setLoading(true);
    try {
      const [from, to] = monthBounds(0);
      const [previousFrom, previousTo] = monthBounds(-1);
      const [assetRows, rentalRows, currentSummary, previousSummary] = await Promise.all([
        allPages<Asset>("financial/costs", signal),
        allPages<Rental>("financial/digisign-rentals", signal),
        apiClient<Summary>(`financial/summary?from=${from}&to=${to}`, {signal}),
        apiClient<Summary>(`financial/summary?from=${previousFrom}&to=${previousTo}`, {signal}),
      ]);
      if (signal.aborted) return;
      setAssets(assetRows); setRentals(rentalRows); setSummary(currentSummary); setPrevious(previousSummary);
      const results = await Promise.allSettled(Array.from({length:12}, async (_, index) => {
        const [start, end] = monthBounds(index - 11);
        const asOf = index === 11 ? new Date().toISOString().slice(0,10) : end;
        const rows = await allPages<Asset>(`financial/costs?as_of=${asOf}`, signal);
        return {month: start.slice(0,7), assets: rows};
      }));
      if (signal.aborted) return;
      setHistorical(results.flatMap(r => r.status === "fulfilled" ? [r.value] : []));
      setError(results.some(r => r.status === "rejected") ? "Sebagian riwayat nilai buku tidak tersedia." : "");
      try {
        const [storeRows, options] = await Promise.all([
          allPages<{store_code:string; store_name:string}>("cmdb/stores", signal),
          apiClient<{areas:{id:string; name:string}[]}>("cmdb/stores/options", {signal}),
        ]);
        if (!signal.aborted) {
          setStores(storeRows.map(s => ({id:s.store_code, name:`${s.store_code} · ${s.store_name}`})));
          setAreas(Object.fromEntries(options.areas.map(a => [a.id,a.name])));
        }
      } catch { if (!signal.aborted) setStores([]); }
    } catch { if (!signal.aborted) setError("Data finansial tidak tersedia. Periksa akses perusahaan."); }
    finally { if (!signal.aborted) setLoading(false); }
  }, [company]);
  useEffect(() => { const abort = new AbortController(); queueMicrotask(() => {if (!abort.signal.aborted) void load(abort.signal);}); return () => abort.abort(); }, [load, revision]);
  const currencies = Array.from(new Set(["IDR", ...assets.map(a => a.currency), ...rentals.map(r => r.currency), ...(summary?.totals.map(t => t.currency) ?? [])])).sort();
  const selectedAssets = assets.filter(a => a.currency === currency);
  const trend: TrendPoint[] = historical.map(point => ({month:point.month, book:Number(point.assets.filter(a => a.currency === currency).reduce((sum,a) => sum + units(a.book_value), BigInt(0)))/10000}));
  const current = summary?.totals.find(t => t.currency === currency);
  const prior = previous?.totals.find(t => t.currency === currency);
  return <main className="space-y-6"><div className="flex flex-wrap items-end justify-between gap-4"><div><p className="text-sm font-medium text-blue-600">FINANCE & BUDGETING</p><h1 className="text-3xl font-bold">Alokasi Biaya Infrastruktur</h1><p className="mt-1 text-slate-500">Pantau nilai aset, biaya operasional, dan sewa Digisign.</p></div><div className="flex gap-2"><select aria-label="Mata uang" className="rounded-lg border bg-transparent px-3 py-2" value={currency} onChange={e => setCurrency(e.target.value)}>{currencies.map(c => <option key={c}>{c}</option>)}</select><button onClick={() => setDialog(true)} className="flex items-center gap-2 rounded-lg bg-blue-700 px-4 py-2 text-white"><Plus size={18}/> Catat pengeluaran</button></div></div>{error && <p role="alert" className="rounded bg-red-50 p-3 text-red-700">{error}</p>}{!company && <p>Pilih perusahaan untuk melihat data finansial.</p>}{loading && <p role="status">Memuat data finansial…</p>}<CostSummaryCards assets={selectedAssets} current={current} previous={prior} currency={currency}/><p className="text-sm text-slate-500">Total biaya kepemilikan bulan ini {money(units(current?.total_cost ?? null), currency)}</p><AssetCostChart summary={summary} trend={trend} areas={areas} currency={currency}/><section className="rounded-xl border p-5"><h2 className="mb-4 text-lg font-semibold">Jadwal sewa Digisign</h2><DigisignRentalTable rentals={rentals}/></section>{dialog && <ExpenseFormDialog assets={assets} stores={stores} close={() => setDialog(false)} saved={() => setRevision(r => r + 1)}/>}</main>;
}
