import { cookies } from "next/headers";
import { redirect } from "next/navigation";
import type { ReactNode } from "react";
import { AppSidebar } from "@/components/layout/AppSidebar";
import { DashboardContent } from "@/components/layout/DashboardContent";
import { HeaderNav } from "@/components/layout/HeaderNav";
import { SidebarProvider } from "@/components/layout/SidebarProvider";
import { TenantProvider } from "@/context/TenantContext";

export const metadata = { title: "Dashboard | OmniSight" };
export default async function DashboardLayout({ children }: { children: ReactNode }) {
  if (!(await cookies()).get("omnisight_session")?.value) redirect("/login");
  return <TenantProvider><SidebarProvider><div className="min-h-dvh bg-[#f5f7f8] md:flex">
    <AppSidebar /><div className="min-w-0 flex-1"><HeaderNav /><DashboardContent>{children}</DashboardContent></div>
  </div></SidebarProvider></TenantProvider>;
}
