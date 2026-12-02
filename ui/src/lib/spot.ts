// "Ask about this spot": the map facts for one point, turned into a chat message.
// The server lists nearby places (GET /api/maps/spot); the page adds elevation from
// the Terrain-RGB tiles and what the overlay and basemap tiles show at the point.

import type { Geometry, Position } from 'geojson';
import { formatElevation } from './elevation';
import type { NearPlace, SpotResponse } from './types';

const KM_PER_MI = 1.609344;

/** Plain words for a gazetteer or overlay kind. Water labels say what the map cannot know. */
export function kindLabel(kind: string): string {
  const labels: Record<string, string> = {
    hospital: 'hospital',
    shelter: 'shelter site, listed, may not be open',
    assembly_point: 'assembly point',
    drinking_water: 'drinking water, as mapped',
    water_source: 'water source, may not be drinkable',
    water_point: 'water source, may not be drinkable',
    water_well: 'well, may not be drinkable',
    water_tank: 'water tank, may not be drinkable',
    spring: 'spring, may not be drinkable',
    fuel: 'fuel',
    fire_station: 'fire station',
    neighbourhood: 'neighborhood',
  };
  return labels[kind] ?? kind.replace(/_/g, ' ');
}

/** FEMA flood zone kinds from the overlays file. */
export function floodLabel(kind: string, zone?: string): string {
  const z = zone ? ` (zone ${zone})` : '';
  switch (kind) {
    case 'floodway':
      return `a FEMA regulatory floodway${z}`;
    case '1pct':
      return `a FEMA 1% annual chance flood zone, the "100-year" flood area${z}`;
    case '0.2pct':
      return `a FEMA 0.2% annual chance flood zone, the "500-year" flood area${z}`;
    default:
      return `a FEMA flood zone${z}`;
  }
}

function ringContains(ring: Position[], x: number, y: number): boolean {
  let inside = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i];
    const [xj, yj] = ring[j];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}

/** Is [lon, lat] inside a Polygon or MultiPolygon (holes respected)? */
export function polygonContains(geometry: Geometry, lon: number, lat: number): boolean {
  const polys = geometry.type === 'Polygon' ? [geometry.coordinates] : geometry.type === 'MultiPolygon' ? geometry.coordinates : [];
  return polys.some((rings) => rings.length > 0 && ringContains(rings[0], lon, lat) && !rings.slice(1).some((h) => ringContains(h, lon, lat)));
}

/** "0.4 mi north", "2.1 mi southwest". */
export function farAndWhere(p: NearPlace): string {
  const mi = p.distance_km / KM_PER_MI;
  const d = mi < 0.1 ? `${Math.round(p.distance_km * 1000)} m` : `${mi.toFixed(1)} mi`;
  return `${d} ${p.direction}`;
}

export interface SpotFacts {
  lat: number;
  lon: number;
  /** Metres, or null when there is no elevation data at the point. */
  elevationM: number | null;
  /** Flood zones holding the point; null when the flood layer was not checked. */
  flood: string[] | null;
  /** Named areas holding the point: parks, forests, lakes. */
  areas: string[];
  /** Features drawn right at the point: hospitals, shelters, water sources. */
  marked: string[];
  spot: SpotResponse | null;
}

/** Same words as the server's notice for a spot outside every detailed region. */
export const WORLD_ONLY_NOTICE = 'No detailed map here. The world map shows towns and main roads only.';

const NEAREST_LABELS: [string, string][] = [
  ['settlement', 'Nearest town or place'],
  ['hospital', 'Nearest hospital'],
  ['shelter', 'Nearest shelter site (listed; may not be open)'],
  ['drinking_water', 'Nearest drinking water (as mapped)'],
  ['fire_station', 'Nearest fire station'],
  ['police', 'Nearest police'],
  ['pharmacy', 'Nearest pharmacy'],
];

/** One line per fact, plain sentences. */
export function spotFactLines(f: SpotFacts): string[] {
  const lines: string[] = [];
  const region = f.spot?.region ? ` (${f.spot.region})` : '';
  lines.push(`Location: ${f.lat.toFixed(5)}, ${f.lon.toFixed(5)}${region}`);
  const worldOnly = !!(f.spot?.outside_region && f.spot.overview);
  if (worldOnly) {
    lines.push(`Map region: ${f.spot?.notice ?? WORLD_ONLY_NOTICE} No hospitals, shelters, water sources, or flood zones are mapped here`);
  } else if (f.spot?.outside_region) {
    lines.push('Map region: this spot is outside the offline map on this stick, so no places are listed for it');
  } else if (f.spot?.notice) {
    lines.push(`Map region: ${f.spot.notice}`);
  }
  lines.push(f.elevationM !== null ? `Elevation: about ${formatElevation(f.elevationM)}` : 'Elevation: no elevation data here');
  if (worldOnly) {
    lines.push('Flood zones: not checked (no flood map here)');
  } else if (f.flood === null) {
    lines.push('Flood zones: not checked (no flood layer here)');
  } else if (f.flood.length) {
    lines.push(`Flood zones: inside ${[...new Set(f.flood)].join('; ')}. FEMA flood maps can be out of date.`);
  } else {
    lines.push('Flood zones: not inside a mapped FEMA flood zone. FEMA flood maps can be out of date.');
  }
  if (f.areas.length) lines.push(`Inside: ${[...new Set(f.areas)].join('; ')}`);
  if (f.marked.length) lines.push(`Marked at this spot: ${[...new Set(f.marked)].join('; ')}`);
  const listed = new Set<string>();
  for (const [key, label] of NEAREST_LABELS) {
    const p = f.spot?.nearest[key];
    if (!p) continue;
    listed.add(`${p.name}|${p.kind}`);
    const kind = key === 'settlement' ? ` (${kindLabel(p.kind)})` : '';
    lines.push(`${label}: ${p.name}${kind}, ${farAndWhere(p)}`);
  }
  const others = (f.spot?.nearby ?? []).filter((p) => !listed.has(`${p.name}|${p.kind}`));
  if (others.length) {
    lines.push(`Other places nearby: ${others.map((p) => `${p.name} (${kindLabel(p.kind)}), ${farAndWhere(p)}`).join('; ')}`);
  }
  return lines;
}

export const DEFAULT_SPOT_QUESTION = 'What should I know about this spot?';

/** The chat message: the user's question, then the facts. */
export function spotMessage(f: SpotFacts, question: string): string {
  const q = question.trim() || DEFAULT_SPOT_QUESTION;
  return [
    q,
    '',
    'Map facts for this spot (from the offline map on this stick; distances are straight-line):',
    ...spotFactLines(f).map((l) => `- ${l}`),
  ].join('\n');
}
