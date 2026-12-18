"use client";
import { Button } from "@/components/ui/button";
import * as Dialog from "@radix-ui/react-dialog";
import { PanelLeft, X } from "lucide-react";
import { useState } from "react";
import { AppSidebar } from "./AppSidebar";

export function MobileNav({ sections }: { sections: string[] }) {
  const [open, setOpen] = useState(false);
  return <Dialog.Root open={open} onOpenChange={setOpen}>
    <Dialog.Trigger asChild><Button variant="ghost" className="icon-button studio-icon-button mobile-menu" aria-label="Buka navigasi"><PanelLeft size={17} aria-hidden="true" /></Button></Dialog.Trigger>
    <Dialog.Portal><Dialog.Overlay className="mobile-overlay" /><Dialog.Content className="mobile-drawer">
      <Dialog.Title className="sr-only">Navigasi Utama</Dialog.Title>
      <Dialog.Description className="sr-only">Menu Modul North Axis</Dialog.Description>
      <Dialog.Close className="drawer-close" aria-label="Tutup navigasi"><X size={20} /></Dialog.Close>
      <AppSidebar sections={sections} onNavigate={() => setOpen(false)} />
    </Dialog.Content></Dialog.Portal>
  </Dialog.Root>;
}
