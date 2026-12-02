"use client";

import Link from "next/link";
import { useRef, useState } from "react";
import { useTenant } from "@/context/TenantContext";
import { shellRequest } from "@/services/tenant";

export function UserProfileDropdown() {
  const { data } = useTenant();
  const menu = useRef<HTMLDetailsElement>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  async function logout() {
    setPending(true);
    try {
      const result = await shellRequest("logout", null, { method: "POST" });
      window.location.replace(result.revoked ? "/login" : "/login?logout=local");
    } catch { setError("Gagal keluar. Coba lagi."); setPending(false); }
  }
  return <details ref={menu} className="relative" onKeyDown={e => {
    if (e.key === "Escape" && menu.current) { menu.current.open = false; menu.current.querySelector("summary")?.focus(); }
  }} onBlur={e => { if (!e.currentTarget.contains(e.relatedTarget)) e.currentTarget.open = false; }}>
    <summary aria-label="Menu akun" className="grid h-9 w-9 cursor-pointer list-none place-items-center rounded-full bg-teal-800 font-semibold text-white">
      {data?.profile.full_name.charAt(0).toLocaleUpperCase() || "A"}</summary>
    <div className="absolute right-0 z-20 mt-2 w-64 space-y-2 rounded-lg border bg-white p-4 text-sm shadow-lg">
      {data && <><strong>{data.profile.full_name}</strong><p className="break-words">{data.profile.email}</p>
        <p>{data.profile.role_name} · MFA {data.profile.is_mfa_active ? "aktif" : "nonaktif"}</p>
        <Link className="block underline" href="/account/profile" onClick={() => { if (menu.current) menu.current.open = false; }}>Edit profil</Link>
        <Link className="block underline" href="/account/security" onClick={() => { if (menu.current) menu.current.open = false; }}>Pengaturan keamanan</Link></>}
      <button disabled={pending} onClick={logout} className="font-medium text-red-700">{pending ? "Memproses…" : "Keluar"}</button>
      {error && <p role="alert">{error}</p>}
    </div>
  </details>;
}
