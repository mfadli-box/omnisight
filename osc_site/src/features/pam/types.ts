export type Asset = { asset_id: string; name: string; protocol: "ssh" | "rdp" | "browser"; host_ip: string; port: number; is_active: boolean };
export type Session = { session: { session_id: string; started_at: string }; websocket_path: string; websocket_protocol: string; websocket_ticket: string };
export function openSocket(session: Session) {
  const path = session.websocket_path;
  if (!/^\/api\/v1\/pam\/sessions\/[0-9a-f-]+\/ws$/i.test(path)) throw new Error("Alamat tunnel tidak valid");
  const url = new URL(path, window.location.origin);
  url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
  return new WebSocket(url, [session.websocket_protocol, session.websocket_ticket]);
}
