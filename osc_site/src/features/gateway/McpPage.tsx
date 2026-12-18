"use client";
import { Button } from "@/components/ui/button";
import { useWorkspaceCompany } from "@/components/layout/workspace-company";
import { useState } from "react";
import * as Tabs from "@radix-ui/react-tabs";
import { useCompanyStore } from "@/store/useCompanyStore";
import { useSettingsResource } from "@/features/settings/useSettingsResource";
import { SettingsError, SettingsSkeleton, SettingsToast, useSettingsNotice } from "@/features/settings/SettingsUi";
import styles from "@/features/settings/settings.module.css";
import type { Company } from "@/types/company";
import { McpToolTable } from "./McpToolTable";
import { McpRegisterDialog } from "./McpRegisterDialog";
import { McpTesterPanel } from "./McpTesterPanel";
import { McpLogViewer } from "./McpLogViewer";
import { logSchema, pageSchema, toolSchema, type Tool } from "./types";

const toolsSchema = pageSchema(toolSchema);
const logsSchema = pageSchema(logSchema);

function Workspace({ company }: { company: Company }) {
  const tools = useSettingsResource(company.id, "gateway/mcp/tools?page_size=100", toolsSchema.parse);
  const logs = useSettingsResource(company.id, "gateway/mcp/logs?page_size=100", logsSchema.parse);
  const [tab, setTab] = useState("tools");
  const [editing, setEditing] = useState<Tool | null | undefined>();
  const [selected, setSelected] = useState<Tool>();
  const notices = useSettingsNotice();
  return <section className={styles.directory}><header className="studio-section-heading studio-dashboard-heading"><div><h1>MCP Gateway</h1><p>{company.name}</p></div><Button onClick={() => setEditing(null)}>Tambah konektor</Button></header>
    <Tabs.Root value={tab} onValueChange={setTab}><Tabs.List className="flex flex-wrap gap-2 mb-5" aria-label="MCP Gateway">
      <Tabs.Trigger className="table-action" value="tools">Registered Tools</Tabs.Trigger><Tabs.Trigger className="table-action" value="tester">Interactive Tester</Tabs.Trigger><Tabs.Trigger className="table-action" value="logs">Invocation Logs</Tabs.Trigger>
    </Tabs.List>
    <div className={styles.tableCard}>
      {tools.failed ? <SettingsError message="Daftar konektor gagal dimuat. Periksa izin GW01 dan ketersediaan backend." retry={tools.refresh} /> : !tools.data ? <SettingsSkeleton /> : <>
        <Tabs.Content value="tools"><McpToolTable tools={tools.data.items} edit={setEditing} test={(tool) => { setSelected(tool); setTab("tester"); }} />{tools.data.total > tools.data.items.length && <p>Menampilkan 100 konektor pertama.</p>}</Tabs.Content>
        <Tabs.Content value="tester"><McpTesterPanel key={selected?.tool_id} company={company.id} tools={tools.data.items} initial={selected} onDone={logs.refresh} /></Tabs.Content>
        <Tabs.Content value="logs">{logs.failed ? <SettingsError message="Log gagal dimuat." retry={logs.refresh} /> : logs.data ? <><McpLogViewer logs={logs.data.items} />{logs.data.total > logs.data.items.length && <p>Menampilkan 100 log terbaru.</p>}</> : <SettingsSkeleton />}</Tabs.Content>
      </>}
    </div></Tabs.Root>
    {editing !== undefined && <McpRegisterDialog company={company.id} tool={editing ?? undefined} close={() => setEditing(undefined)} saved={() => { setEditing(undefined); tools.refresh(); notices.setNotice({ message: "Konektor berhasil disimpan." }); }} />}
    {notices.notice && <SettingsToast notice={notices.notice} dismiss={notices.dismiss} />}
  </section>;
}
export function McpPage() {
  const company = useWorkspaceCompany();
  const current = useCompanyStore((state) => state.currentCompanyId);
  return current === company.id ? <Workspace key={company.id} company={company} /> : <SettingsSkeleton />;
}
