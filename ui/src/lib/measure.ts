// Map ruler: straight-line distances between points the user taps.

export type LonLat = [number, number];

const EARTH_M = 6_371_008.8;
const M_PER_MI = 1609.344;

/** Great-circle distance in metres between two [lon, lat] points. */
export function distanceM(a: LonLat, b: LonLat): number {
  const rad = Math.PI / 180;
  const la1 = a[1] * rad;
  const la2 = b[1] * rad;
  const dla = la2 - la1;
  const dlo = (b[0] - a[0]) * rad;
  const h = Math.sin(dla / 2) ** 2 + Math.cos(la1) * Math.cos(la2) * Math.sin(dlo / 2) ** 2;
  return 2 * EARTH_M * Math.asin(Math.min(1, Math.sqrt(h)));
}

/** Total length of a path of points, in metres. */
export function pathLengthM(points: LonLat[]): number {
  let total = 0;
  for (let i = 1; i < points.length; i++) total += distanceM(points[i - 1], points[i]);
  return total;
}

/** Bearing in degrees (0 = north, clockwise) from a to b. */
export function bearingDeg(a: LonLat, b: LonLat): number {
  const rad = Math.PI / 180;
  const la1 = a[1] * rad;
  const la2 = b[1] * rad;
  const dlo = (b[0] - a[0]) * rad;
  const y = Math.sin(dlo) * Math.cos(la2);
  const x = Math.cos(la1) * Math.sin(la2) - Math.sin(la1) * Math.cos(la2) * Math.cos(dlo);
  return ((Math.atan2(y, x) / rad) + 360) % 360;
}

const COMPASS = ['north', 'northeast', 'east', 'southeast', 'south', 'southwest', 'west', 'northwest'];

/** "north", "southwest", ... */
export function compass(deg: number): string {
  return COMPASS[Math.floor((((deg % 360) + 360) % 360 + 22.5) / 45) % 8];
}

/** Miles and kilometres, or feet and metres when short: "1.24 mi (2.00 km)", "820 ft (250 m)". */
export function formatDistance(m: number): string {
  const mi = m / M_PER_MI;
  if (mi < 0.1) {
    const ft = Math.round((m * 3.28084) / 10) * 10;
    return `${ft.toLocaleString('en-US')} ft (${Math.round(m).toLocaleString('en-US')} m)`;
  }
  const digits = mi < 10 ? 2 : 1;
  return `${mi.toFixed(digits)} mi (${(m / 1000).toFixed(digits)} km)`;
}

/** "about 25 min", "about 1 h 10 min". */
export function formatDuration(s: number): string {
  const min = Math.max(1, Math.round(s / 60));
  if (min < 60) return `about ${min} min`;
  return `about ${Math.floor(min / 60)} h ${min % 60} min`;
}
