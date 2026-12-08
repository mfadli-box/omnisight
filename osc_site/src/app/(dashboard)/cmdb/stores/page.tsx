import { redirect } from "next/navigation";
import { StoreTable } from "@/components/cmdb/StoreTable";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";

export const metadata = { title: "Aset toko | OmniSight" };

export default async function StoresPage() {
  const session = await readSession();
  const company = companies().find(({ id }) => id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fcmdb%2Fstores");
  return <StoreTable company={company} />;
}
