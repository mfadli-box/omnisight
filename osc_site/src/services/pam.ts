import { pamSessions, recordingPage } from "@/validations/pam.schema";
import { tenantFetch } from "./tenant";

function check(response: Response, failed: string) {
  if (response.ok) return;
  const messages: Record<number, string> = {
    401: "Sesi telah berakhir. Masuk kembali untuk melanjutkan.",
    403: "Anda tidak memiliki izin untuk tindakan ini.",
    404: "Sumber daya tidak tersedia untuk akun ini.",
    409: "Pemutaran tersedia setelah sesi ditutup.",
  };
  throw new Error(messages[response.status] ?? failed);
}

export async function readPamSessions(company: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/pam/sessions", { company_id: company, area_id: null }, { signal });
  check(response, "Daftar sesi gagal dimuat.");
  return pamSessions.parse(await response.json());
}

export async function readPamRecording(company: string, session: string, after: number | null, signal: AbortSignal) {
  const query = after === null ? "" : "?after=" + after;
  const response = await tenantFetch("/api/proxy/pam/sessions/" + session + "/recording" + query,
    { company_id: company, area_id: null }, { signal });
  check(response, "Rekaman gagal dimuat.");
  return recordingPage.parse(await response.json());
}

export async function downloadRdp(company: string, credential: string, signal: AbortSignal) {
  const response = await tenantFetch("/api/proxy/pam/rdp/launch/" + credential, { company_id: company, area_id: null },
    { method: "POST", signal });
  check(response, "Berkas koneksi RDP gagal diunduh.");
  return response.blob();
}
