"use client";
import * as Dialog from "@radix-ui/react-dialog";
import { Menu, X } from "lucide-react";
import { useState } from "react";
import { AppSidebar } from "./AppSidebar";

export function MobileNav({ sections }: { sections: string[] }) {
  const [open, setOpen] = useState(false);
  return <Dialog.Root open={open} onOpenChange={setOpen}>
    <Dialog.Trigger asChild><button className="icon-button mobile-menu" aria-label="Buka navigasi"><Menu size={20} /></button></Dialog.Trigger>
    <Dialog.Portal><Dialog.Overlay className="mobile-overlay" /><Dialog.Content className="mobile-drawer">
      <Dialog.Title className="sr-only">Navigasi utama</Dialog.Title>
      <Dialog.Description className="sr-only">Menu modul OmniSight</Dialog.Description>
      <Dialog.Close className="drawer-close" aria-label="Tutup navigasi"><X size={20} /></Dialog.Close>
      <AppSidebar sections={sections} onNavigate={() => setOpen(false)} />
    </Dialog.Content></Dialog.Portal>
  </Dialog.Root>;
}
