import { redirect } from "next/navigation";
import { NginxPage } from "@/components/gateway/NginxPage";
import { companies } from "@/lib/companies";
import { readSession } from "@/lib/session";

export const metadata = { title: "Nginx Reverse Proxy | OmniSight" };

export default async function Page() {
  const session = await readSession();
  const company = companies().find((entry) => entry.id === session?.companyId);
  if (!session?.refreshToken || !company) redirect("/login?next=%2Fgateway%2Fnginx");
  return <NginxPage company={company} />;
}
