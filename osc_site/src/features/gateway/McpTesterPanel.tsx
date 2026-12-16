"use client";
import { useState } from "react";
import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import { ApiError, apiClient } from "@/lib/api-client";
import type { Tool } from "./types";

export function McpTesterPanel({ company, tools, initial, onDone }: { company: string; tools: Tool[]; initial?: Tool; onDone: () => void }) {
  const [selected, setSelected] = useState(initial?.tool_id ?? "");
  const [payload, setPayload] = useState("{}");
  const [result, setResult] = useState("");
  const [busy, setBusy] = useState(false);
  async function execute() {
    try {
      const value: unknown = JSON.parse(payload);
      if (!value || Array.isArray(value) || typeof value !== "object" || Object.keys(value).length) throw new Error("Payload harus berupa objek kosong {}.");
      if (!tools.some((tool) => tool.tool_id === selected && tool.is_active)) throw new Error("Pilih konektor aktif.");
      setBusy(true);
      const data = await apiClient(`gateway/mcp/tools/${selected}/invoke`, { method: "POST", headers: { "Content-Type": "application/json", "X-Company-ID": company }, body: JSON.stringify(value) });
      setResult(JSON.stringify({ http_status: 200, response: data }, null, 2));
    } catch (error) {
      setResult(JSON.stringify({ http_status: error instanceof ApiError ? error.status : null, error: error instanceof Error ? error.message : "Eksekusi gagal" }, null, 2));
    } finally { setBusy(false); onDone(); }
  }
  return <div className="grid gap-4"><SearchableCombobox label="Konektor" options={tools.filter((tool) => tool.is_active).map((tool) => ({ id: tool.tool_id, name: `${tool.tool_name} · ${tool.endpoint_url}` }))} value={selected} onChange={setSelected} />
    <label className="grid gap-2">Request JSON<textarea className="rounded border p-3 font-mono text-sm bg-[var(--surface)]" rows={5} value={payload} onChange={(event) => setPayload(event.target.value)} /></label>
    <p>Tool health_check menerima objek kosong dan mengembalikan status kesehatan.</p>
    <button className="table-action w-fit" disabled={busy} onClick={execute}>{busy ? "Menjalankan…" : "Execute Tool"}</button>
    {result && <pre aria-live="polite" className="overflow-auto rounded bg-[var(--bg)] p-4">{result}</pre>}
  </div>;
}
