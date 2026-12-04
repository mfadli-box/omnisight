"use client";

import { useEffect, useRef } from "react";
import * as monaco from "monaco-editor/esm/vs/editor/editor.api";
import "monaco-editor/esm/vs/basic-languages/yaml/yaml.contribution";
import { parseDocument } from "yaml";

self.MonacoEnvironment = {
  getWorker() {
    return new Worker(new URL("monaco-editor/esm/vs/editor/editor.worker.js", import.meta.url));
  },
};

export default function MonacoComposeEditor({ onChange }: {
  onChange: (yaml: string, error: string) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!host.current) return;
    const model = monaco.editor.createModel("", "yaml");
    const editor = monaco.editor.create(host.current, {
      model, automaticLayout: true, minimap: { enabled: false }, ariaLabel: "docker-compose.yml",
      scrollBeyondLastLine: false, tabSize: 2, insertSpaces: true, theme: "vs-dark",
    });
    const listener = model.onDidChangeContent(() => {
      const yaml = model.getValue();
      if (new Blob([JSON.stringify({ compose_yaml: yaml })]).size > 128 * 1024) {
        monaco.editor.setModelMarkers(model, "compose", []);
        onChange(yaml, "Ukuran permintaan melebihi 128 KiB.");
        return;
      }
      const errors = parseDocument(yaml, { prettyErrors: false }).errors;
      monaco.editor.setModelMarkers(model, "compose", errors.map(error => {
        const start = model.getPositionAt(error.pos[0]);
        const end = model.getPositionAt(error.pos[1]);
        return { severity: monaco.MarkerSeverity.Error, message: error.message,
          startLineNumber: start.lineNumber, startColumn: start.column,
          endLineNumber: end.lineNumber, endColumn: end.column };
      }));
      const first = errors[0];
      onChange(yaml, first ? `YAML tidak valid pada baris ${model.getPositionAt(first.pos[0]).lineNumber}. ${first.message}` : "");
    });
    return () => { listener.dispose(); editor.dispose(); model.dispose(); };
  }, [onChange]);
  return <div ref={host} className="h-80 min-w-0 overflow-hidden rounded-md" />;
}
