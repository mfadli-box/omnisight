"use client";

import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { FieldError } from "@/components/ui/field";

export type AuditDetail = { old_state: unknown; new_state: unknown; diff: { path: string; old_value?: unknown; new_value?: unknown }[] };

export function VisualDiffModal({ detail, open, close, error }: {
  detail: AuditDetail | null;
  open: boolean;
  close: () => void;
  error: boolean;
}) {
  return <Dialog open={open} onOpenChange={next => { if (!next) close(); }}>
    <DialogContent className="w-[min(94vw,1000px)]">
      <DialogTitle>Perbandingan perubahan</DialogTitle>
      <DialogDescription>Bandingkan nilai sebelum dan sesudah perubahan.</DialogDescription>
      {error ? <FieldError>Detail audit gagal dimuat.</FieldError> : !detail ? <p role="status">Memuat detail…</p> :
        <div className="mt-4 grid gap-4 md:grid-cols-2">
          {(["old_value", "new_value"] as const).map(key => {
            const before = key === "old_value";
            return <Card key={key} className="p-4">
              <h3>{before ? "Kondisi lama" : "Kondisi baru"}</h3>
              <details open>
                <summary>JSON</summary>
                <pre className="overflow-auto rounded-md bg-[var(--soft)] p-3">{JSON.stringify(before ? detail.old_state : detail.new_state, null, 2)}</pre>
              </details>
              <h4>Perubahan</h4>
              {detail.diff.map(change => <div key={change.path}
                className={`my-2 rounded-md border-l-4 bg-[var(--soft)] p-3 ${before ? "border-red-500" : "border-emerald-500"}`}>
                <code className="break-all">{change.path || "/"}</code>
                <pre className="overflow-auto">{Object.hasOwn(change, key) ? JSON.stringify(change[key], null, 2) : "Tidak ada"}</pre>
              </div>)}
            </Card>;
          })}
        </div>}
      <div className="mt-4 flex justify-end">
        <DialogClose asChild><Button variant="outline">Tutup</Button></DialogClose>
      </div>
    </DialogContent>
  </Dialog>;
}
