import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import { companies } from "@/lib/companies";
import { AppShell } from "@/components/layout/app-shell";
export default async function Layout({ children }: { children: React.ReactNode }) { const jar=await cookies(); const company=jar.get("company_id")?.value; if(!company||!jar.get("refresh_token")||!companies().some(c=>c.id===company)) redirect("/login"); return <AppShell companies={companies()} initialCompany={company}>{children}</AppShell>; }
