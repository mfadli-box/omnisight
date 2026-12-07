export const dynamic = "force-dynamic";
import { companies } from "@/lib/companies";
import { LoginForm } from "@/components/auth/LoginForm";
export default async function LoginPage({ searchParams }: { searchParams: Promise<{ company?: string }> }) { const list = companies(); const requested = (await searchParams).company; const initialCompany = list.find(company => company.id === requested)?.id ?? ""; return <main className="login-page"><div className="login-intro"><div className="brand">◈ OmniSight</div><h1>Visibilitas penuh untuk operasi Anda.</h1><p>Pantau infrastruktur, aset, dan layanan dalam satu ruang kerja.</p><span>INFRASTRUCTURE INTELLIGENCE</span></div><div className="login-panel"><LoginForm companies={list} initialCompany={initialCompany} /></div></main>; }
