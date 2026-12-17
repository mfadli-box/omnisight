"use client";
import { Field, FieldLabel, FieldError } from "@/components/ui/field";
import { NativeSelect } from "@/components/ui/native-select";
import { useForm, useWatch } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { apiClient } from "@/lib/api-client";
import { SettingsDialog, FormActions, TextField, ActiveField } from "@/features/settings/SettingsUi";
import styles from "@/features/settings/settings.module.css";
import { registrationSchema, type Tool } from "./types";
import { useState } from "react";

export function McpRegisterDialog({ company, tool, close, saved }: { company: string; tool?: Tool; close: () => void; saved: () => void }) {
  const [error, setError] = useState("");
  const form = useForm({ resolver: zodResolver(registrationSchema), defaultValues: { endpoint_url: tool?.endpoint_url ?? "", auth_type: tool?.auth_type ?? "none" as const, api_key: "", rate_limit_per_min: tool?.rate_limit_per_min ?? 10 } });
  const auth = useWatch({ control: form.control, name: "auth_type" });
  const [active, setActive] = useState(tool?.is_active ?? true);
  async function send(body: object) {
    try { await apiClient(tool ? `gateway/mcp/tools/${tool.tool_id}` : "gateway/mcp/tools", { method: tool ? "PUT" : "POST", headers: { "Content-Type": "application/json", "X-Company-ID": company }, body: JSON.stringify(body) }); saved(); }
    catch { setError("Penyimpanan gagal. Periksa izin dan persetujuan endpoint pada server."); }
  }
  return <SettingsDialog title={tool ? "Edit konektor" : "Daftarkan konektor"} description="Pemeriksaan kesehatan MCP" busy={form.formState.isSubmitting} close={close}>
    <form className={styles.form} onSubmit={tool ? (event) => { event.preventDefault(); void send({ is_active: active, rate_limit_per_min: Number(form.getValues("rate_limit_per_min")), ...(form.getValues("api_key") ? { api_key: form.getValues("api_key") } : {}) }); } : form.handleSubmit((values) => send({ ...values, tool_name: "health_check", api_key: values.auth_type === "none" ? null : values.api_key }))}>
      <fieldset disabled={form.formState.isSubmitting}>
        <TextField id="mcp-name" label="Nama tool" value="health_check" readOnly />
        <TextField id="mcp-endpoint" label="Endpoint URL" readOnly={!!tool} {...form.register("endpoint_url")} error={form.formState.errors.endpoint_url?.message} />
        <Field><FieldLabel htmlFor="mcp-auth">Tipe autentikasi</FieldLabel><NativeSelect id="mcp-auth" disabled={!!tool} {...form.register("auth_type")}><option value="none">None</option><option value="bearer">Bearer</option><option value="api_key">API key</option></NativeSelect></Field>
        {auth !== "none" && <TextField id="mcp-key" label={tool ? "Kunci baru (opsional)" : "Kunci API"} type="password" autoComplete="new-password" {...form.register("api_key")} error={form.formState.errors.api_key?.message} />}
        <TextField id="mcp-rate" label="Batas per menit" type="number" min={1} max={60} {...form.register("rate_limit_per_min", { valueAsNumber: true })} error={form.formState.errors.rate_limit_per_min?.message} />
        {tool && <ActiveField checked={active} onCheckedChange={setActive} />}
      </fieldset>
      {error && <FieldError>{error}</FieldError>}
      <FormActions busy={form.formState.isSubmitting} disabled={false} />
    </form>
  </SettingsDialog>;
}
