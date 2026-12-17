"use client";

import { useEffect, useState } from "react";
import { useRouter } from "next/navigation";
import * as Dialog from "@radix-ui/react-dialog";
import { Command } from "cmdk";
import { LayoutDashboard, Search } from "lucide-react";
import { visibleNavigation } from "./navigation";

export function SearchDialog({ sections }: { sections: string[] }) {
  const [open, setOpen] = useState(false);
  const router = useRouter();

  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (event.key.toLowerCase() !== "j" || (!event.metaKey && !event.ctrlKey) || event.altKey || event.shiftKey) return;
      event.preventDefault();
      setOpen((shown) => !shown);
    }
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, []);

  function navigate(href: string) {
    setOpen(false);
    router.push(href);
  }

  return <Dialog.Root open={open} onOpenChange={setOpen}>
    <Dialog.Trigger className="studio-search-trigger" aria-label="Cari halaman" aria-keyshortcuts="Control+J Meta+J">
      <Search size={16} aria-hidden="true" /><span>Cari halaman</span><kbd>Ctrl / ⌘ J</kbd>
    </Dialog.Trigger>
    <Dialog.Portal>
      <Dialog.Overlay className="mobile-overlay" />
      <Dialog.Content className="studio-search-dialog">
        <Dialog.Title className="sr-only">Cari halaman</Dialog.Title>
        <Dialog.Description className="sr-only">Buka menu yang tersedia di perusahaan aktif.</Dialog.Description>
        <Command label="Ketik nama halaman">
          <div className="studio-search-input"><Search size={17} aria-hidden="true" />
            <Command.Input placeholder="Ketik nama halaman…" />
          </div>
          <Command.List>
            <Command.Empty>Halaman tidak ditemukan.</Command.Empty>
            <Command.Group heading="Ruang kerja">
              <Command.Item value="Ringkasan" onSelect={() => navigate("/dashboard")}>
                <LayoutDashboard size={16} aria-hidden="true" />Ringkasan
              </Command.Item>
            </Command.Group>
            {visibleNavigation(sections).map(({ label, items }) => (
              <Command.Group heading={label} key={label}>
                {items.map(({ icon: Icon, name, href }) => (
                  <Command.Item value={name} keywords={[label]} key={href} onSelect={() => navigate(href)}>
                    <Icon size={16} aria-hidden="true" />{name}
                  </Command.Item>
                ))}
              </Command.Group>
            ))}
          </Command.List>
        </Command>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}
