"use client";
import { Building2, Wallet, CalendarClock, Wrench } from "lucide-react";
import { money, units, type Asset, type Totals } from "./types";

export function CostSummaryCards({ assets, current, previous, currency }: { assets: Asset[]; current?: Totals; previous?: Totals; currency: string }) {
  const cost = assets.reduce((sum, a) => sum + units(a.purchase_cost), BigInt(0));
  const book = assets.reduce((sum, a) => sum + units(a.book_value), BigInt(0));
  const expense = units(current?.operational_expenses ?? null);
  const before = units(previous?.operational_expenses ?? null);
  const trend = before === BigInt(0) ? (expense === BigInt(0) ? "Tidak berubah" : "Tidak ada pembanding") : `${expense >= before ? "+" : "−"}${Number((expense >= before ? expense - before : before - expense) * BigInt(10000) / before) / 100}% dari bulan lalu`;
  const cards = [
    { icon: Building2, label: "Nilai aset perolehan", value: money(cost, currency) },
    { icon: Wallet, label: "Nilai buku terkini", value: money(book, currency) },
    { icon: CalendarClock, label: "Sewa Digisign bulan ini", value: money(units(current?.recurring_fees ?? null), currency) },
    { icon: Wrench, label: "Biaya operasional bulan ini", value: money(expense, currency), detail: trend },
  ];
  return <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">{cards.map(({icon: Icon, label, value, detail}) => <div key={label} className="rounded-xl border p-5"><Icon size={20} className="mb-3 text-blue-600"/><p className="text-sm text-slate-500">{label}</p><strong className="mt-1 block text-xl">{value}</strong>{detail && <p className="mt-1 text-xs text-slate-500">{detail}</p>}</div>)}</div>;
}
