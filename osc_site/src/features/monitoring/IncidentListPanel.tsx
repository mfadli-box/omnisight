"use client";
export function IncidentListPanel({ unavailable = true }: { unavailable?: boolean }) { return <section><h3 className="font-semibold">Riwayat insiden</h3><p className="text-sm text-gray-500">{unavailable ? "Data insiden belum tersedia." : "Tidak ada insiden."}</p></section>; }
