export const dynamic = "force-dynamic";
import { companies } from "@/lib/companies";
import { LoginForm } from "@/components/features/login-form";
export default function LoginPage() { return <main className="login-page"><div className="login-intro"><div className="brand">◈ OmniSight</div><h1>Visibilitas penuh untuk operasi Anda.</h1><p>Pantau infrastruktur, aset, dan layanan dalam satu ruang kerja.</p><span>INFRASTRUCTURE INTELLIGENCE</span></div><div className="login-panel"><LoginForm companies={companies()} /></div></main>; }
