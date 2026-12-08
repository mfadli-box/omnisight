import { notFound, redirect } from "next/navigation";
import { StoreDetailView } from "@/components/cmdb/StoreDetailView";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";
import { storeCodePattern } from "@/lib/validations/cmdb";

export const metadata = { title: "Detail toko | OmniSight" };

export default async function StorePage({ params }: { params: Promise<{ code: string }> }) {
  const { code } = await params;
  if (!storeCodePattern.test(code)) notFound();
  const session = await readSession();
  const company = companies().find(({ id }) => id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fcmdb%2Fstores");
  return <StoreDetailView company={company} code={code} />;
}
