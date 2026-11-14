// Offline directions (GET /api/maps/route): types, labels, and links.

import { formatDistance, formatDuration } from './measure';
import type { ShowPlace } from './types';

export type Profile = 'car' | 'foot';

/** A start or end point the user picked. */
export interface Endpoint {
  lat: number;
  lon: number;
  label: string;
}

export interface RouteStep {
  instruction: string;
  road: string;
  maneuver: 'depart' | 'turn' | 'continue' | 'ramp' | 'arrive' | string;
  modifier: string | null;
  distance_m: number;
  time_s: number;
  lat: number;
  lon: number;
}

export interface RouteResponse {
  region: string;
  profile: Profile;
  distance_m: number;
  time_s: number;
  /** [lon, lat] pairs. */
  line: [number, number][];
  steps: RouteStep[];
  start: { lat: number; lon: number; dist_m: number };
  end: { lat: number; lon: number; dist_m: number };
  notice: string;
}

/** Shown before and with every route. Same words as the server's notice. */
export const ROUTE_NOTICE =
  'Roads may be closed or damaged after a disaster, and these directions do not know it. Check the way ahead and follow official detours.';

export function profileLabel(p: Profile): string {
  return p === 'foot' ? 'on foot' : 'by car';
}

/** "4.21 mi (6.78 km), about 12 min by car" */
export function routeSummary(r: RouteResponse): string {
  return `${formatDistance(r.distance_m)}, ${formatDuration(r.time_s)} ${profileLabel(r.profile)}`;
}

/** Notes about where the route meets the road, when the picked point is off it. */
export function offRoadNotes(r: RouteResponse): string[] {
  const notes: string[] = [];
  if (r.start.dist_m >= 30) notes.push(`The start is ${formatDistance(r.start.dist_m)} from the nearest road on the map.`);
  if (r.end.dist_m >= 30) notes.push(`The destination is ${formatDistance(r.end.dist_m)} from the nearest road on the map.`);
  return notes;
}

/** "Then 0.30 mi (0.48 km)" style distance for a step, or '' for arrival. */
export function stepDistance(s: RouteStep): string {
  return s.maneuver === 'arrive' || s.distance_m <= 0 ? '' : formatDistance(s.distance_m);
}

const point = (p: { lat: number; lon: number }) => `${p.lat.toFixed(5)},${p.lon.toFixed(5)}`;

/** Query string for GET /api/maps/route. */
export function routeQuery(from: { lat: number; lon: number }, to: { lat: number; lon: number }, profile: Profile): string {
  return `from=${point(from)}&to=${point(to)}&profile=${profile}`;
}

/** `#/map?from=..&to=..&profile=..&fname=..&tname=..`: open the map with this route. */
export function routeHref(from: Endpoint, to: Endpoint, profile: Profile): string {
  const p = new URLSearchParams();
  p.set('from', point(from));
  p.set('to', point(to));
  p.set('profile', profile);
  if (from.label) p.set('fname', from.label.slice(0, 200));
  if (to.label) p.set('tname', to.label.slice(0, 200));
  return `#/map?${p.toString()}`;
}

/** Link for a place an answer found: its route when get_directions made one. */
export function placeHref(p: ShowPlace, mapHref: (f: { lat: number; lon: number; zoom?: number | null; label?: string }) => string): string {
  if (p.route) {
    const [flat, flon] = p.route.from;
    const [tlat, tlon] = p.route.to;
    return routeHref({ lat: flat, lon: flon, label: p.route.from_name }, { lat: tlat, lon: tlon, label: p.name }, p.route.profile);
  }
  return mapHref({ lat: p.lat, lon: p.lon, zoom: p.zoom, label: p.name });
}

export function placeLinkText(p: ShowPlace): string {
  return p.route ? `Show the route to ${p.name} on the map` : `Show ${p.name} on the map`;
}

/**
 * One link per place: when the answer found a place and then a route to it,
 * keep the route. Order is kept.
 */
export function mergePlaces(places: ShowPlace[]): ShowPlace[] {
  const key = (p: ShowPlace) => `${p.name}|${p.lat.toFixed(5)}|${p.lon.toFixed(5)}`;
  const out: ShowPlace[] = [];
  for (const p of places) {
    const i = out.findIndex((q) => key(q) === key(p));
    if (i < 0) out.push(p);
    else if (p.route && !out[i].route) out[i] = p;
  }
  return out;
}

/** `lat,lon` → point, or null. */
export function parsePoint(v: string | null): { lat: number; lon: number } | null {
  if (!v) return null;
  const m = /^\s*(-?\d+(?:\.\d+)?)\s*,\s*(-?\d+(?:\.\d+)?)\s*$/.exec(v);
  if (!m) return null;
  const lat = Number(m[1]);
  const lon = Number(m[2]);
  return Math.abs(lat) <= 90 && Math.abs(lon) <= 180 ? { lat, lon } : null;
}
