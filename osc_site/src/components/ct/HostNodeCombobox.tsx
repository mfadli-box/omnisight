"use client";

import { SearchableCombobox } from "@/components/ui/searchable-combobox";
import type { DockerHost } from "@/validations/stacks.schema";

export default function HostNodeCombobox({ hosts, value, disabled, onChange }: {
  hosts: DockerHost[];
  value: DockerHost | null;
  disabled?: boolean;
  onChange: (host: DockerHost | null) => void;
}) {
  const options = hosts.map(host => ({
    id: host.host_id,
    label: host.host_name,
    sublabel: [host.host_ip ?? "IP belum tercatat", host.status].join(" · "),
  }));
  return <SearchableCombobox label="Target host" options={options}
    value={options.find(option => option.id === value?.host_id) ?? null} disabled={disabled}
    onChange={option => onChange(hosts.find(host => host.host_id === option?.id) ?? null)} />;
}
