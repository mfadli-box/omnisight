export type ExportColumn = { id: string; label: string };
export type ExportRow = Record<string, unknown>;

function text(value: unknown): string {
  if (value == null) return "";
  if (typeof value === "object") return JSON.stringify(value);
  return String(value);
}

function safeCell(value: unknown): string {
  const result = text(value);
  return /^[\s]*[=+\-@\t\r]/.test(result) ? `'${result}` : result;
}

async function download(blob: Blob, filename: string) {
  const { saveAs } = await import("file-saver");
  saveAs(blob, filename);
}

/** Menghasilkan CSV untuk diunduh dan mengembalikan kontennya. */
export async function exportToCSV(data: ExportRow[], filename: string, columns?: ExportColumn[]) {
  const selected = columns ?? Object.keys(data[0] ?? {}).map((id) => ({ id, label: id }));
  const escape = (value: unknown) => `"${safeCell(value).replaceAll('"', '""')}"`;
  const csv = "\uFEFF" + [selected.map((column) => column.label), ...data.map((row) => selected.map((column) => row[column.id]))].map((row) => row.map(escape).join(",")).join("\r\n");
  await download(new Blob([csv], { type: "text/csv;charset=utf-8" }), `${filename}.csv`);
  return csv;
}

export async function exportToJSON(data: ExportRow[], filename: string) {
  await download(new Blob([JSON.stringify(data, null, 2)], { type: "application/json;charset=utf-8" }), `${filename}.json`);
}

export async function exportToXLSX(data: ExportRow[], columns: ExportColumn[], filename: string) {
  const { default: writeExcelFile } = await import("write-excel-file/browser");
  const header = columns.map((column) => ({
    value: column.label, fontWeight: "bold" as const, color: "#ffffff", backgroundColor: "#25544b",
  }));
  const rows = data.map((row) => columns.map((column) => ({ value: text(row[column.id]) })));
  const sizing = columns.map((column) => ({
    width: Math.min(60, data.reduce(
      (width, row) => Math.max(width, text(row[column.id]).length + 2),
      Math.max(12, column.label.length + 2),
    )),
  }));
  await writeExcelFile([header, ...rows], { columns: sizing }).toFile(`${filename}.xlsx`);
}
