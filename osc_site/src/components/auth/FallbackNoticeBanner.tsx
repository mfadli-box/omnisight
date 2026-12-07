import { AlertTriangle } from "lucide-react";
import { Alert } from "@/components/ui/alert";

export function FallbackNoticeBanner() {
  return <Alert variant="warning"><AlertTriangle size={20} aria-hidden="true" /><div><strong>Mode pemulihan aktif</strong><p>Server HRIS utama sedang tidak terjangkau. Sistem saat ini berjalan dalam Mode Pemulihan Cadangan (Fallback Recovery Mode).</p></div></Alert>;
}
