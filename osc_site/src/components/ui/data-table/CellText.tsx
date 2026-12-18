"use client";

import * as Popover from "@radix-ui/react-popover";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import styles from "./data-table.module.css";

const limit = 100;
const graphemes = new Intl.Segmenter("id", { granularity: "grapheme" });

/** Only shorten display text. TanStack keeps the original value for filters and exports. */
export function CellText({ children, formatted }: { children: string; formatted?: ReactNode }) {
  if (children.length > limit) {
    let count = 0;
    for (const { index } of graphemes.segment(children)) {
      if (count++ === limit) {
        return <FullText value={children} preview={children.slice(0, index)} />;
      }
    }
  }
  return formatted ?? children;
}

function FullText({ value, preview }: { value: string; preview: string }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  function show() {
    clearTimeout(timer.current);
    setOpen(true);
  }
  function leave() {
    // Allow the pointer to cross the gap between the cell and its portal.
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setOpen(false), 200);
  }

  return <Popover.Root open={open} onOpenChange={setOpen}>
    <Popover.Anchor asChild>
      <span className={styles.preview} tabIndex={0} aria-describedby={open ? id : undefined}
        onPointerEnter={event => { if (event.pointerType === "mouse") show(); }}
        onPointerLeave={event => { if (event.pointerType === "mouse") leave(); }}
        onFocus={show} onBlur={() => setOpen(false)} onClick={show}
        onKeyDown={event => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            show();
          }
        }}>{preview}…</span>
    </Popover.Anchor>
    <Popover.Portal>
      <Popover.Content id={id} role="tooltip" className={styles.tooltip}
        side="top" sideOffset={5} collisionPadding={12} hideWhenDetached
        onOpenAutoFocus={event => event.preventDefault()}
        onCloseAutoFocus={event => event.preventDefault()}
        onPointerEnter={show} onPointerLeave={event => { if (event.pointerType === "mouse") leave(); }}
        onPointerDown={event => { if (event.pointerType === "mouse") event.preventDefault(); }}>
        {value}
      </Popover.Content>
    </Popover.Portal>
  </Popover.Root>;
}
