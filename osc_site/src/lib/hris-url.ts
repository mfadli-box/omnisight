export const hrisMessage = "Gunakan HTTPS atau HTTP lokal tanpa kredensial, query, atau fragmen.";
export const hrisHint = "Masukkan URL tanpa parameter login. Server menentukan GET atau POST untuk setiap URL ASMX. HTTP lokal tidak mengenkripsi kata sandi.";

export function validHrisLink(value: string) {
  if (new TextEncoder().encode(value).length > 2048 || !/^https?:\/\/[^/@]+(?:\/|$)/i.test(value)
      || /[?#\\\s\p{Cc}]/u.test(value)) return false;
  try {
    const url = new URL(value);
    const host = url.hostname;
    if (url.username || url.password || url.port === "0" || host === "localhost" || host.endsWith(".localhost")) return false;
    if (/^\d+\.\d+\.\d+\.\d+$/.test(host)) {
      const [a, b] = host.split(".").map(Number);
      return url.protocol === "http:" && (a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168));
    }
    if (!host.split(".").every(part => /^[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?$/i.test(part))) return false;
    return url.protocol === "http:" || (!url.port && host.includes(".") && !host.endsWith(".local"));
  } catch {
    return false;
  }
}
