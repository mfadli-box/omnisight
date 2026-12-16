import "server-only";
import { createCipheriv, createDecipheriv, createHash, randomBytes } from "node:crypto";
import { readFile } from "node:fs/promises";
import { cookies } from "next/headers";

export const SESSION_COOKIE = "omnisight_session";
export const PLATFORM_COOKIE = "omnisight_platform_session";
export type Session = { companyId: string; accessToken?: string; refreshToken?: string; challengeToken?: string; expiresAt: number };
const options = { httpOnly: true, secure: true, sameSite: "lax" as const, path: "/" };

async function key() {
  const secret = process.env.BFF_SESSION_SECRET_FILE
    ? (await readFile(process.env.BFF_SESSION_SECRET_FILE, "utf8")).trim()
    : process.env.BFF_SESSION_SECRET;
  if (!secret || Buffer.byteLength(secret) < 32) throw new Error("BFF session key unavailable");
  return createHash("sha256").update("omnisight-bff-session-v1\0").update(secret).digest();
}

export async function readSession(cookieName = SESSION_COOKIE): Promise<Session | null> {
  const value = (await cookies()).get(cookieName)?.value;
  if (!value || value.length > 12000) return null;
  try {
    const bytes = Buffer.from(value, "base64url");
    if (bytes.length < 29) return null;
    const decipher = createDecipheriv("aes-256-gcm", await key(), bytes.subarray(0, 12));
    decipher.setAuthTag(bytes.subarray(12, 28));
    const session = JSON.parse(Buffer.concat([decipher.update(bytes.subarray(28)), decipher.final()]).toString()) as Session;
    if (typeof session.companyId !== "string" || !Number.isFinite(session.expiresAt) || session.expiresAt <= Date.now() / 1000) return null;
    if ((session.companyId === "platform") !== (cookieName === PLATFORM_COOKIE)) return null;
    return session;
  } catch { return null; }
}

export async function writeSession(session: Session, cookieName = SESSION_COOKIE) {
  const nonce = randomBytes(12);
  const cipher = createCipheriv("aes-256-gcm", await key(), nonce);
  const ciphertext = Buffer.concat([cipher.update(JSON.stringify(session)), cipher.final()]);
  const value = Buffer.concat([nonce, cipher.getAuthTag(), ciphertext]).toString("base64url");
  if (value.length > 3800) throw new Error("session cookie too large");
  const jar = await cookies();
  jar.set(cookieName, value, { ...options, maxAge: Math.max(0, Math.floor(session.expiresAt - Date.now() / 1000)) });
  if (cookieName === PLATFORM_COOKIE) return;
  for (const name of ["access_token", "refresh_token", "mfa_token", "company_id"]) {
    if (jar.has(name)) jar.set(name, "", { ...options, maxAge: 0 });
  }
}

export async function clearSession(cookieName = SESSION_COOKIE) {
  (await cookies()).set(cookieName, "", { ...options, maxAge: 0 });
}

export function tokenExpiry(token: string): number {
  try {
    const payload = JSON.parse(Buffer.from(token.split(".")[1], "base64url").toString());
    return typeof payload.exp === "number" && Number.isFinite(payload.exp) ? payload.exp : 0;
  } catch { return 0; }
}
