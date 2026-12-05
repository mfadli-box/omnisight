import { open, type CityResponse, type Reader } from "maxmind";
import { locationSchema, type Threat } from "@/validations/threats.schema";

let database: Promise<Reader<CityResponse>> | undefined;

export async function locateThreats(events: Threat[]) {
  const path = process.env.GEOIP_CITY_DB;
  if (!path || !events.length) return events;
  try {
    database ??= open<CityResponse>(path, { watchForUpdates: true, watchForUpdatesNonPersistent: true });
    const lookup = await database;
    return events.map(event => {
      if (event.location) return event;
      const record = lookup.get(event.source_ip);
      const location = locationSchema.safeParse({
        latitude: record?.location?.latitude,
        longitude: record?.location?.longitude,
        name: [record?.city?.names?.en, record?.country?.names?.en].filter(Boolean).join(", "),
      });
      return location.success ? { ...event, location: location.data } : event;
    });
  } catch {
    database = undefined;
    return events;
  }
}
