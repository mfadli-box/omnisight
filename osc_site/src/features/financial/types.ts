export type Asset = { asset_id: string; store_id: string | null; area_id: string | null; category: string; purchase_cost: string; book_value: string | null; currency: string; purchase_date: string };
export type Rental = { rental_id: string; store_id: string; vendor_name: string; monthly_fee: string; currency: string; contract_start: string; contract_end: string; payment_status: string; next_billing_date: string | null };
export type Totals = { currency: string; purchase_cost: string; operational_expenses: string; recurring_fees: string; total_cost: string };
export type Summary = { totals: Totals[]; by_area_category: (Totals & { area_id: string | null; category: string })[] };
export type Page<T> = { items: T[]; total: number };
export function units(value: string | null): bigint {
  if (!value) return BigInt(0);
  const [whole, fraction = ""] = value.split(".");
  return BigInt(whole) * BigInt(10000) + BigInt(fraction.padEnd(4, "0").slice(0, 4));
}
export function money(value: bigint, currency: string): string {
  const whole = value / BigInt(10000);
  const fraction = (value % BigInt(10000)).toString().padStart(4, "0").replace(/0+$/, "");
  return `${currency} ${whole.toLocaleString("id-ID")}${fraction ? "," + fraction : ""}`;
}
export function monthBounds(offset: number): [string, string] {
  const now = new Date();
  const start = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + offset, 1));
  const end = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth() + offset + 1, 0));
  return [start.toISOString().slice(0, 10), end.toISOString().slice(0, 10)];
}
