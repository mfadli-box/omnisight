import { notFound } from "next/navigation";
import { StoreDetailView } from "@/features/cmdb/StoreDetailView";
import { storeCodePattern } from "@/features/cmdb/schema";

export const metadata = { title: "Detail toko | North Axis" };

export default async function StorePage({ params }: { params: Promise<{ code: string }> }) {
  const { code } = await params;
  if (!storeCodePattern.test(code)) notFound();
  return <StoreDetailView code={code} />;
}
