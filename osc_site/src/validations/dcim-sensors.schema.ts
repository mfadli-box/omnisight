import { z } from "zod";
import { displayText } from "./hardware.schema";

const time = z.iso.datetime({ offset: true }).nullable();
export const sensorsSchema = z.array(z.object({
  host: displayText, measured_at: time, cpu_temperature_c: z.number().nullable(),
  fan_rpm: z.number().nullable(), power_watts: z.number().nullable(), overheated_at: time,
  overheat_temperature_c: z.number().nullable(),
}));
