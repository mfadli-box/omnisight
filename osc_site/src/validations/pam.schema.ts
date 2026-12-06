import { z } from "zod";
import { displayText } from "./hardware.schema";

export const pamProtocol = z.enum(["SSH", "RDP"]);
const time = z.iso.datetime({ offset: true });
export const pamSessions = z.array(z.object({
  id: z.uuid(), title: displayText, operator: displayText, protocol: pamProtocol,
  started_at: time, ended_at: time.nullable(), active: z.boolean(), replay_available: z.boolean(),
})).max(100);
export type PamSession = z.infer<typeof pamSessions>[number];

export const recordingCursor = z.number().int().min(0).max(999999999999);
const marker = z.object({
  sequence: recordingCursor, kind: z.enum(["start", "in", "end", "interrupted"]), data: z.null(),
});
const output = z.object({
  sequence: recordingCursor, kind: z.enum(["out", "err"]), data: z.base64().max(96 * 1024),
});
export const recordingPage = z.object({
  frames: z.array(z.union([marker, output])).max(16),
  next_after: recordingCursor.nullable(),
  complete: z.boolean(),
});
export type PamFrame = z.infer<typeof recordingPage>["frames"][number];
