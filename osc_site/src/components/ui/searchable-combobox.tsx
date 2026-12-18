"use client";

import { Button } from "@/components/ui/button";
import { Field, FieldLabel } from "@/components/ui/field";
import { useId, useState } from "react";
import * as Popover from "@radix-ui/react-popover";
import { Command } from "cmdk";
import { Check, ChevronsUpDown, Search } from "lucide-react";

export type Option = { id: string; name: string; keywords?: string[] };

type Props = {
  options: Option[];
  value: string;
  onChange: (value: string) => void;
  label: string;
  disabled?: boolean;
  emptyLabel?: string;
  emptyMessage?: string;
  selectedLabel?: string;
  searchPlaceholder?: string;
  onSearchChange?: (query: string) => void;
  errorId?: string;
  triggerRef?: React.Ref<HTMLButtonElement>;
};

function searchable(text: string) {
  return text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLocaleLowerCase("id-ID");
}

function upperFirstWords(text: string) {
  return text.replace(/(^|\s)\p{L}/gu, (letter) => letter.toLocaleUpperCase("id-ID"));
}

export function SearchableCombobox({
  options, value, onChange, label, disabled, emptyLabel, emptyMessage = "Tidak ada hasil.", selectedLabel,
  searchPlaceholder: searchHint = "Cari nama…", onSearchChange, errorId, triggerRef,
}: Props) {
  const id = useId();
  const labelId = `${id}-label`;
  const selectionId = `${id}-selection`;
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const selected = options.find((option) => option.id === value);
  const placeholder = upperFirstWords(emptyLabel ?? `Pilih ${label}`);
  const searchPlaceholder = upperFirstWords(searchHint);
  const term = searchable(query.trim());
  const visible = onSearchChange || !term ? options : options.filter((option) =>
    searchable([option.name, ...(option.keywords ?? [])].join(" ")).includes(term));

  function changeOpen(next: boolean) {
    setOpen(next);
    if (!next) {
      setQuery("");
      onSearchChange?.("");
    }
  }

  function select(next: string) {
    onChange(next);
    changeOpen(false);
  }

  return <Field className="combobox select-search" data-invalid={!!errorId}>
    <FieldLabel id={labelId} htmlFor={id}>{label}</FieldLabel>
    <Popover.Root open={open} onOpenChange={changeOpen} modal>
      <Popover.Trigger asChild>
        <Button variant="outline" id={id} aria-invalid={!!errorId} ref={triggerRef} type="button" className="select-search-trigger"
          aria-labelledby={`${labelId} ${selectionId}`} aria-describedby={errorId} data-invalid={errorId ? "" : undefined}
          disabled={disabled}>
          <span id={selectionId}>{selected?.name ?? selectedLabel ?? placeholder}</span>
          <ChevronsUpDown size={15} aria-hidden="true" />
        </Button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content className="select-search-popover" align="start" sideOffset={5} collisionPadding={10} aria-label={label}>
          <Command label={searchPlaceholder.replace(/…$/, "")} shouldFilter={false}>
            <div className="select-search-input">
              <Search size={16} aria-hidden="true" />
              <Command.Input value={query} onValueChange={(text) => {
                setQuery(text);
                onSearchChange?.(text);
              }} maxLength={160} placeholder={searchPlaceholder} />
            </div>
            <Command.List>
              {visible.length === 0 && <div className="select-search-empty" role="status">{emptyMessage}</div>}
              {visible.map(({ id: optionId, name }) => (
                <Command.Item key={optionId} value={`option:${optionId}`} onSelect={() => select(optionId)}
                  aria-current={value === optionId ? "true" : undefined}>
                  <span>{name}</span>{value === optionId && <Check size={16} aria-hidden="true" />}
                </Command.Item>
              ))}
              {value && !query && <Command.Item value="clear-selection" onSelect={() => select("")}>{placeholder}</Command.Item>}
            </Command.List>
          </Command>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  </Field>;
}
