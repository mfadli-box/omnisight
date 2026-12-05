"use client";

import { useEffect, useRef, useState } from "react";
import { readRules, updateRule } from "@/services/threats";
import type { WafRule } from "@/validations/threats.schema";

const labels = { SQLI_ATTEMPT: "SQL injection", XXE_ATTEMPT: "Entitas XML eksternal", XSS_ATTEMPT: "Cross-site scripting", PATH_TRAVERSAL: "Path traversal" };

export function WafRules({ canUpdate }: { canUpdate: boolean }) {
  const [rules, setRules] = useState<WafRule[] | null>(null);
  const [message, setMessage] = useState("");
  const [busy, setBusy] = useState(false);
  const [revision, setRevision] = useState(0);
  const lifetime = useRef<AbortController | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    lifetime.current = controller;
    setMessage("");
    setRules(null);
    setBusy(true);
    readRules(controller.signal).then(value => {
      if (!controller.signal.aborted) setRules(value);
    }).catch(cause => {
      if (!controller.signal.aborted) setMessage("Status aturan belum dapat dibaca. " + errorText(cause));
    }).finally(() => { if (!controller.signal.aborted) setBusy(false); });
    return () => controller.abort();
  }, [revision]);

  async function toggle(rule: WafRule) {
    const signal = lifetime.current?.signal;
    if (!signal || signal.aborted || busy) return;
    setBusy(true);
    setMessage("");
    try {
      await updateRule(rule, signal);
      const updated = await readRules(signal);
      if (!signal.aborted) {
        setRules(updated);
        setMessage(updated.find(item => item.id === rule.id)?.enabled === !rule.enabled
          ? "Perubahan aturan tersimpan." : "Perubahan aturan belum terkonfirmasi.");
      }
    } catch (cause) {
      if (!signal.aborted) {
        setRules(null);
        setMessage("Perubahan belum terkonfirmasi. " + errorText(cause));
      }
    } finally { if (!signal.aborted) setBusy(false); }
  }

  return <section className="panel space-y-3">
    <h2 className="section-title">Aturan WAF</h2>
    {rules?.map(rule => <label key={rule.id} className="flex items-center justify-between gap-3 border-b py-2">
      {labels[rule.id]}
      <input type="checkbox" role="switch" className="h-5 w-5 accent-teal-700" checked={rule.enabled}
        disabled={!canUpdate || busy} onChange={() => void toggle(rule)} />
    </label>)}
    {rules?.length === 0 && <p>Belum ada aturan yang dapat dikonfigurasi.</p>}
    <p role="status" className="text-sm">{message || (busy ? "Memuat status aturan…" : "")}</p>
    {rules === null && !busy && <button className="underline" onClick={() => setRevision(n => n + 1)}>Coba lagi</button>}
  </section>;
}

function errorText(cause: unknown) {
  return cause instanceof Error && cause.name === "Error" ? cause.message : "Status layanan tidak diketahui.";
}
