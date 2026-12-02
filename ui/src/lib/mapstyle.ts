// Local MapLibre style for the offline region packs. Everything it references is on
// this server: PMTiles under /maps/ (read with the pmtiles protocol) and glyph PBFs
// bundled under glyphs/. No sprites; POIs are circles.
//
// Two tile schemas: our own (`prepstick`, the regional topo packs) and the Protomaps
// basemap (`protomaps`, the world overview and the region add-ons). The world
// overview draws first, then the region add-ons (North America to z13 under the
// street-level z15 ones), then the topo regions, so the most detailed map covers
// the others where they overlap.

import type { StyleSpecification, LayerSpecification, FilterSpecification, ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec';
import type { FeatureCollection } from 'geojson';
import type { MapRegion } from './types';

export type MapTheme = 'light' | 'dark';

/** Layer groups the user can switch on and off. */
export const TOGGLES = [
  { id: 'hillshade', label: 'Hillshade' },
  { id: 'contours', label: 'Contour lines' },
  { id: 'flood', label: 'Flood zones (FEMA)' },
  { id: 'shelters', label: 'Shelter sites' },
  { id: 'hospitals', label: 'Hospitals' },
  { id: 'water', label: 'Water sources' },
  { id: 'pois', label: 'Other places (fuel, pharmacy, police, fire, assembly points)' },
  { id: 'pins', label: 'My pins' },
] as const;

export type ToggleId = (typeof TOGGLES)[number]['id'];
export type Toggles = Record<ToggleId, boolean>;

export const DEFAULT_TOGGLES: Toggles = {
  hillshade: true,
  contours: true,
  flood: false,
  shelters: true,
  hospitals: true,
  water: true,
  pois: true,
  pins: true,
};

const FONT = ['NotoSans-Regular'];
const FONT_MEDIUM = ['NotoSans-Medium'];
const FONT_ITALIC = ['NotoSans-Italic'];

interface Palette {
  nodata: string;
  earth: string;
  forest: string;
  grass: string;
  wetland: string;
  rock: string;
  farm: string;
  residential: string;
  industrial: string;
  park: string;
  water: string;
  waterLine: string;
  road: string;
  casing: string;
  major: string;
  majorCasing: string;
  motorway: string;
  trail: string;
  contour: string;
  contourText: string;
  text: string;
  textMuted: string;
  halo: string;
  waterText: string;
  shadow: string;
  highlight: string;
  flood: string;
  flood500: string;
  hospital: string;
  shelter: string;
  waterSource: string;
  poi: string;
  pin: string;
  here: string;
  ruler: string;
  route: string;
  boundary: string;
  building: string;
  rail: string;
}

const LIGHT: Palette = {
  nodata: '#dedbd3',
  earth: '#f4f2ec',
  forest: '#d3e3c4',
  grass: '#e4ecd3',
  wetland: '#d2e5df',
  rock: '#e4e0d8',
  farm: '#efeedd',
  residential: '#ebe7e1',
  industrial: '#e6e1e8',
  park: '#cde3bd',
  water: '#a6c8e6',
  waterLine: '#7fb0dc',
  road: '#ffffff',
  casing: '#b8b0a4',
  major: '#fbe0a0',
  majorCasing: '#c9a45a',
  motorway: '#f4b97a',
  trail: '#8a6a45',
  contour: '#a07a4c',
  contourText: '#7a5a34',
  text: '#25282b',
  textMuted: '#4c5257',
  halo: '#ffffff',
  waterText: '#2f5f8f',
  shadow: '#4a3f33',
  highlight: '#ffffff',
  flood: '#2f7ad1',
  flood500: '#8db7e8',
  hospital: '#c2271d',
  shelter: '#6b3fb0',
  waterSource: '#1167b1',
  poi: '#5a5f66',
  pin: '#d1460f',
  here: '#1a5fd0',
  ruler: '#1f1f1f',
  route: '#0a6e8a',
  boundary: '#9a8f9f',
  building: '#dcd5ca',
  rail: '#9a9590',
};

const DARK: Palette = {
  nodata: '#101214',
  earth: '#1c1f22',
  forest: '#1e2a21',
  grass: '#222a20',
  wetland: '#1c2a29',
  rock: '#26272a',
  farm: '#24251f',
  residential: '#25272b',
  industrial: '#28252b',
  park: '#1f2e20',
  water: '#1b3349',
  waterLine: '#2c5478',
  road: '#4a5057',
  casing: '#16181a',
  major: '#7a6a43',
  majorCasing: '#16181a',
  motorway: '#8f6a42',
  trail: '#b39572',
  contour: '#a68a62',
  contourText: '#c6a87e',
  text: '#e6e8ea',
  textMuted: '#b5bbc1',
  halo: '#121416',
  waterText: '#8cc0ee',
  shadow: '#000000',
  highlight: '#9aa3ad',
  flood: '#4b9bf0',
  flood500: '#2f5e8f',
  hospital: '#ff7a70',
  shelter: '#b892f2',
  waterSource: '#6cb8ff',
  poi: '#aab1b8',
  pin: '#ff8a4c',
  here: '#8ab4ff',
  ruler: '#f2f2f2',
  route: '#5cc8e6',
  boundary: '#6c6575',
  building: '#2b2d30',
  rail: '#5d6268',
};

export function palette(theme: MapTheme): Palette {
  return theme === 'dark' ? DARK : LIGHT;
}

/** `pmtiles://` URL for a layer file, absolute so the pmtiles fetcher resolves it. */
export function pmtilesUrl(origin: string, url: string): string {
  return `pmtiles://${origin}${url}`;
}

/** Glyph URL template on this server. Font folders have no spaces, so no escaping. */
export function glyphsUrl(origin: string, basePath: string): string {
  const base = basePath.endsWith('/') ? basePath : basePath + '/';
  return `${origin}${base}glyphs/{fontstack}/{range}.pbf`;
}

export interface StyleInput {
  origin: string;
  basePath: string;
  regions: MapRegion[];
  theme: MapTheme;
  toggles: Toggles;
  pins: FeatureCollection;
  here: FeatureCollection;
  focus: FeatureCollection;
  /** Map ruler: a LineString and its points (`label` = running distance). */
  ruler?: FeatureCollection;
  /** Directions: the route LineString, and start (`role: start`) and end points. */
  route?: FeatureCollection;
}

const EMPTY: FeatureCollection = { type: 'FeatureCollection', features: [] };

const vis = (on: boolean) => (on ? 'visible' : 'none') as 'visible' | 'none';

function kindIn(kinds: string[]): FilterSpecification {
  return ['in', ['get', 'kind'], ['literal', kinds]] as FilterSpecification;
}

function kindNotIn(kinds: string[]): FilterSpecification {
  return ['!', ['in', ['get', 'kind'], ['literal', kinds]]] as FilterSpecification;
}

const TRAILS = ['path', 'footway', 'bridleway', 'cycleway', 'steps'];

/** POI kinds behind each point toggle (raw OSM values, in both schemas). */
const POI_KINDS = ['pharmacy', 'fuel', 'police', 'fire_station', 'assembly_point'];
const WATER_KINDS = ['drinking_water', 'water_point', 'spring', 'water_well', 'water_tank'];

/** A circle and its label for a point layer: ids `<name>-<region>` and `<name>-label-<region>`. */
function circleLayers(
  name: string,
  regionId: string,
  p: Palette,
  source: string,
  sourceLayer: string,
  color: string,
  on: boolean,
  filter?: FilterSpecification,
): LayerSpecification[] {
  return [
    {
      id: `${name}-${regionId}`,
      type: 'circle',
      source,
      'source-layer': sourceLayer,
      ...(filter ? { filter } : {}),
      layout: { visibility: vis(on) },
      paint: {
        'circle-color': color,
        'circle-radius': ['interpolate', ['linear'], ['zoom'], 9, 3, 14, 6],
        'circle-stroke-color': p.halo,
        'circle-stroke-width': 1.5,
      },
    },
    {
      id: `${name}-label-${regionId}`,
      type: 'symbol',
      source,
      'source-layer': sourceLayer,
      ...(filter ? { filter } : {}),
      minzoom: 12,
      layout: {
        visibility: vis(on),
        'text-field': ['coalesce', ['get', 'name'], ''],
        'text-font': FONT,
        'text-size': 11,
        'text-offset': [0, 0.9],
        'text-anchor': 'top',
        'text-optional': true,
      },
      paint: { 'text-color': color, 'text-halo-color': p.halo, 'text-halo-width': 1.5 },
    },
  ];
}
const MAJOR = ['primary', 'secondary', 'trunk'];

/** Layers for one region; ids are suffixed with the region id. */
function regionLayers(r: MapRegion, p: Palette, t: Toggles): LayerSpecification[] {
  const kinds = new Set(r.layers.map((l) => l.kind));
  const id = (s: string) => `${s}-${r.id}`;
  const base = id('basemap');
  const out: LayerSpecification[] = [];
  if (kinds.has('basemap')) {
    out.push(
      { id: id('earth'), type: 'fill', source: base, 'source-layer': 'earth', paint: { 'fill-color': p.earth } },
      {
        id: id('landcover'),
        type: 'fill',
        source: base,
        'source-layer': 'landcover',
        paint: {
          'fill-color': [
            'match',
            ['get', 'kind'],
            'forest', p.forest,
            ['scrub', 'heath'], p.forest,
            ['grassland', 'meadow', 'grass'], p.grass,
            'wetland', p.wetland,
            ['bare_rock', 'scree', 'sand', 'beach', 'glacier'], p.rock,
            p.farm,
          ],
          'fill-opacity': 0.9,
        },
      },
      {
        id: id('landuse'),
        type: 'fill',
        source: base,
        'source-layer': 'landuse',
        paint: {
          'fill-color': [
            'match',
            ['get', 'kind'],
            ['park', 'nature_reserve', 'national_park', 'protected_area', 'golf_course', 'recreation_ground'], p.park,
            ['industrial', 'quarry', 'military'], p.industrial,
            p.residential,
          ],
          'fill-opacity': ['match', ['get', 'kind'], ['national_park', 'protected_area', 'nature_reserve'], 0.35, 0.7],
        },
      },
    );
  }
  if (kinds.has('hillshade')) {
    out.push({
      id: id('hillshade'),
      type: 'hillshade',
      source: id('hillshade'),
      layout: { visibility: vis(t.hillshade) },
      paint: {
        'hillshade-exaggeration': 0.45,
        'hillshade-shadow-color': p.shadow,
        'hillshade-highlight-color': p.highlight,
        'hillshade-accent-color': p.shadow,
      },
    });
  }
  if (kinds.has('basemap')) {
    out.push(
      {
        id: id('water'),
        type: 'fill',
        source: base,
        'source-layer': 'water',
        filter: ['==', ['geometry-type'], 'Polygon'],
        paint: { 'fill-color': p.water },
      },
      {
        id: id('waterway'),
        type: 'line',
        source: base,
        'source-layer': 'water',
        filter: ['==', ['geometry-type'], 'LineString'],
        paint: {
          'line-color': p.waterLine,
          'line-width': ['interpolate', ['linear'], ['zoom'], 9, ['match', ['get', 'kind'], 'river', 1.2, 0.4], 14, ['match', ['get', 'kind'], 'river', 3, 1.2]],
        },
      },
    );
  }
  if (kinds.has('overlays')) {
    out.push(
      {
        id: id('flood'),
        type: 'fill',
        source: id('overlays'),
        'source-layer': 'flood_zones',
        layout: { visibility: vis(t.flood) },
        paint: {
          'fill-color': ['match', ['get', 'kind'], '0.2pct', p.flood500, p.flood],
          'fill-opacity': ['match', ['get', 'kind'], '0.2pct', 0.25, 'floodway', 0.5, 0.35],
        },
      },
    );
  }
  if (kinds.has('contours')) {
    out.push(
      {
        id: id('contours'),
        type: 'line',
        source: id('contours'),
        'source-layer': 'contours',
        layout: { visibility: vis(t.contours) },
        paint: {
          'line-color': p.contour,
          'line-opacity': ['case', ['get', 'idx'], 0.7, 0.4],
          'line-width': ['case', ['get', 'idx'], 1.1, 0.5],
        },
      },
      {
        id: id('contour-labels'),
        type: 'symbol',
        source: id('contours'),
        'source-layer': 'contours',
        filter: ['==', ['get', 'idx'], true],
        minzoom: 12,
        layout: {
          visibility: vis(t.contours),
          'symbol-placement': 'line',
          'text-field': ['concat', ['to-string', ['get', 'ele_ft']], ' ft'],
          'text-font': FONT,
          'text-size': 10,
          'symbol-spacing': 400,
        },
        paint: { 'text-color': p.contourText, 'text-halo-color': p.halo, 'text-halo-width': 1.2 },
      },
    );
  }
  if (kinds.has('basemap')) {
    const roadWidth = (minor: number, major: number): unknown => [
      'interpolate',
      ['exponential', 1.5],
      ['zoom'],
      8,
      ['match', ['get', 'kind'], 'motorway', major * 0.6, MAJOR, major * 0.4, minor * 0.2],
      14,
      ['match', ['get', 'kind'], 'motorway', major * 2.6, MAJOR, major * 2.2, ['residential', 'unclassified', 'tertiary', 'living_street'], minor * 2, minor * 1.2],
    ];
    out.push(
      {
        id: id('trails'),
        type: 'line',
        source: base,
        'source-layer': 'roads',
        filter: kindIn([...TRAILS, 'track']),
        paint: {
          'line-color': p.trail,
          'line-width': ['interpolate', ['linear'], ['zoom'], 12, 0.6, 15, 1.5],
          'line-dasharray': [2, 1.5],
        },
      },
      {
        id: id('road-casing'),
        type: 'line',
        source: base,
        'source-layer': 'roads',
        filter: kindNotIn([...TRAILS, 'track']),
        layout: { 'line-cap': 'round', 'line-join': 'round' },
        paint: {
          'line-color': ['match', ['get', 'kind'], ['motorway', ...MAJOR], p.majorCasing, p.casing],
          'line-width': roadWidth(2.2, 3.4) as never,
          'line-gap-width': 0,
        },
      },
      {
        id: id('roads'),
        type: 'line',
        source: base,
        'source-layer': 'roads',
        filter: kindNotIn([...TRAILS, 'track']),
        layout: { 'line-cap': 'round', 'line-join': 'round' },
        paint: {
          'line-color': ['match', ['get', 'kind'], 'motorway', p.motorway, MAJOR, p.major, p.road],
          'line-width': roadWidth(1.5, 2.6) as never,
        },
      },
      {
        id: id('road-labels'),
        type: 'symbol',
        source: base,
        'source-layer': 'roads',
        minzoom: 12,
        layout: {
          'symbol-placement': 'line',
          'text-field': ['coalesce', ['get', 'name'], ['get', 'ref'], ''],
          'text-font': FONT,
          'text-size': 11,
        },
        paint: { 'text-color': p.textMuted, 'text-halo-color': p.halo, 'text-halo-width': 1.5 },
      },
      ...(['LineString', 'Polygon'] as const).map(
        (geom): LayerSpecification => ({
          id: id(geom === 'LineString' ? 'waterway-labels' : 'water-labels'),
          type: 'symbol',
          source: base,
          'source-layer': 'water',
          minzoom: geom === 'LineString' ? 12 : 11,
          filter: ['all', ['has', 'name'], ['==', ['geometry-type'], geom]],
          layout: {
            'symbol-placement': geom === 'LineString' ? 'line' : 'point',
            'text-field': ['get', 'name'],
            'text-font': FONT_ITALIC,
            'text-size': 11,
          },
          paint: { 'text-color': p.waterText, 'text-halo-color': p.halo, 'text-halo-width': 1.2 },
        }),
      ),
    );
  }
  // Points: overlays first (they carry the richer sources), then basemap POIs.
  const circle = (lid: string, source: string, sourceLayer: string, color: string, on: boolean, filter?: FilterSpecification) =>
    circleLayers(lid, r.id, p, source, sourceLayer, color, on, filter);
  if (kinds.has('basemap')) {
    out.push(
      ...circle('pois', base, 'pois', p.poi, t.pois, kindIn(POI_KINDS)),
      {
        id: id('peaks'),
        type: 'symbol',
        source: base,
        'source-layer': 'pois',
        filter: kindIn(['peak']),
        minzoom: 11,
        layout: {
          // Text only: a ▲ glyph would need a glyph range this build does not ship.
          'text-field': ['coalesce', ['get', 'name'], ''],
          'text-font': FONT,
          'text-size': 11,
          'text-optional': true,
        },
        paint: { 'text-color': p.contourText, 'text-halo-color': p.halo, 'text-halo-width': 1.5 },
      },
    );
  }
  if (kinds.has('overlays')) {
    const ov = id('overlays');
    out.push(
      ...circle('water-sources', ov, 'water_sources', p.waterSource, t.water),
      ...circle('shelters', ov, 'shelters', p.shelter, t.shelters),
      ...circle('hospitals', ov, 'hospitals', p.hospital, t.hospitals),
    );
  } else if (kinds.has('basemap')) {
    out.push(
      ...circle('water-sources', base, 'pois', p.waterSource, t.water, kindIn(WATER_KINDS)),
      ...circle('shelters', base, 'pois', p.shelter, t.shelters, kindIn(['shelter'])),
      ...circle('hospitals', base, 'pois', p.hospital, t.hospitals, kindIn(['hospital'])),
    );
  }
  if (kinds.has('basemap')) {
    out.push({
      id: id('places'),
      type: 'symbol',
      source: base,
      'source-layer': 'places',
      layout: {
        'text-field': ['get', 'name'],
        'text-font': FONT_MEDIUM,
        'text-size': ['match', ['get', 'kind'], 'city', 16, 'town', 14, 'village', 12, 11],
        'symbol-sort-key': ['match', ['get', 'kind'], 'city', 0, 'town', 1, 'village', 2, 3],
      },
      paint: { 'text-color': p.text, 'text-halo-color': p.halo, 'text-halo-width': 1.8 },
    });
  }
  return out;
}

/**
 * Label text for Protomaps tiles: the English name, else the local name when it is
 * in Latin script (the tiles set `script` for other scripts). The glyphs on the
 * stick cover Latin only, so other names are left blank rather than drawn as boxes.
 */
export const LATIN_LABEL: ExpressionSpecification = [
  'coalesce',
  ['get', 'name:en'],
  ['case', ['any', ['!', ['has', 'script']], ['==', ['get', 'script'], 'Latin']], ['coalesce', ['get', 'name'], ''], ''],
];

/** Layers for a pack in the Protomaps basemap schema: the world overview, or a region add-on. */
function protomapsLayers(r: MapRegion, p: Palette, t: Toggles): LayerSpecification[] {
  if (!r.layers.some((l) => l.kind === 'basemap')) return [];
  return r.overview ? overviewLayers(r, p) : addonLayers(r, p, t);
}

/** The world overview (z0 to z8): land, water, borders, main roads, and place labels. */
function overviewLayers(r: MapRegion, p: Palette): LayerSpecification[] {
  const id = (s: string) => `${s}-${r.id}`;
  const source = id('basemap');
  const shown: FilterSpecification = ['<=', ['coalesce', ['get', 'min_zoom'], 0], ['+', ['zoom'], 0]] as FilterSpecification;
  return [
    { id: id('earth'), type: 'fill', source, 'source-layer': 'earth', paint: { 'fill-color': p.earth } },
    {
      id: id('landcover'),
      type: 'fill',
      source,
      'source-layer': 'landcover',
      paint: {
        'fill-color': [
          'match',
          ['get', 'kind'],
          ['forest', 'scrub'], p.forest,
          'grassland', p.grass,
          ['barren', 'glacier'], p.rock,
          'urban_area', p.residential,
          p.farm,
        ],
        'fill-opacity': 0.8,
      },
    },
    {
      id: id('landuse'),
      type: 'fill',
      source,
      'source-layer': 'landuse',
      filter: kindIn(['park', 'national_park', 'nature_reserve', 'protected_area', 'forest', 'wood']),
      paint: {
        'fill-color': ['match', ['get', 'kind'], ['forest', 'wood'], p.forest, p.park],
        'fill-opacity': 0.5,
      },
    },
    {
      id: id('water'),
      type: 'fill',
      source,
      'source-layer': 'water',
      filter: ['==', ['geometry-type'], 'Polygon'],
      paint: { 'fill-color': p.water },
    },
    {
      id: id('waterway'),
      type: 'line',
      source,
      'source-layer': 'water',
      filter: ['==', ['geometry-type'], 'LineString'],
      paint: { 'line-color': p.waterLine, 'line-width': ['interpolate', ['linear'], ['zoom'], 5, 0.4, 10, 1.4] },
    },
    {
      id: id('boundaries'),
      type: 'line',
      source,
      'source-layer': 'boundaries',
      filter: kindIn(['country', 'region']),
      layout: { 'line-join': 'round' },
      paint: {
        'line-color': p.boundary,
        'line-width': ['interpolate', ['linear'], ['zoom'], 2, ['match', ['get', 'kind'], 'country', 0.7, 0.3], 8, ['match', ['get', 'kind'], 'country', 1.6, 1]],
        'line-dasharray': ['literal', [3, 2]],
        'line-opacity': ['match', ['get', 'kind'], 'country', 0.9, 0.6],
      },
    },
    {
      id: id('roads'),
      type: 'line',
      source,
      'source-layer': 'roads',
      filter: ['all', kindIn(['highway', 'major_road', 'medium_road']), shown] as FilterSpecification,
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: {
        'line-color': ['match', ['get', 'kind'], 'highway', p.motorway, 'major_road', p.major, p.road],
        'line-width': [
          'interpolate',
          ['exponential', 1.5],
          ['zoom'],
          4,
          ['match', ['get', 'kind'], 'highway', 0.6, 0.3],
          8,
          ['match', ['get', 'kind'], 'highway', 2, 'major_road', 1.4, 0.8],
          12,
          ['match', ['get', 'kind'], 'highway', 4, 'major_road', 3, 2],
        ],
      },
    },
    {
      id: id('water-labels'),
      type: 'symbol',
      source,
      'source-layer': 'water',
      filter: ['all', kindIn(['ocean', 'sea', 'lake', 'bay', 'strait']), ['==', ['geometry-type'], 'Point'], shown] as FilterSpecification,
      layout: {
        'text-field': LATIN_LABEL,
        'text-font': FONT_ITALIC,
        'text-size': ['match', ['get', 'kind'], 'ocean', 14, 'sea', 12, 11],
        'text-max-width': 8,
      },
      paint: { 'text-color': p.waterText, 'text-halo-color': p.halo, 'text-halo-width': 1.2 },
    },
    {
      id: id('places'),
      type: 'symbol',
      source,
      'source-layer': 'places',
      filter: ['all', kindIn(['country', 'region', 'locality']), shown] as FilterSpecification,
      layout: {
        'text-field': LATIN_LABEL,
        'text-font': ['match', ['get', 'kind'], 'locality', ['literal', FONT_MEDIUM], ['literal', FONT]] as never,
        'text-size': [
          'match',
          ['get', 'kind'],
          'country', 13,
          'region', 11,
          ['interpolate', ['linear'], ['coalesce', ['get', 'population_rank'], 6], 6, 11, 15, 16],
        ],
        'text-transform': ['match', ['get', 'kind'], 'locality', 'none', 'uppercase'],
        'text-letter-spacing': ['match', ['get', 'kind'], 'locality', 0, 0.08],
        'text-max-width': 8,
        'symbol-sort-key': ['coalesce', ['get', 'sort_key'], 100],
      },
      paint: {
        'text-color': ['match', ['get', 'kind'], 'locality', p.text, p.textMuted],
        'text-halo-color': p.halo,
        'text-halo-width': 1.6,
      },
    },
  ];
}

/**
 * A region add-on (Protomaps basemap to z15): the overview's layers plus every road
 * and path, rail, buildings, land use, road and water names, the point toggles
 * (hospitals, shelters, water, other places), peaks, and neighborhood labels.
 */
function addonLayers(r: MapRegion, p: Palette, t: Toggles): LayerSpecification[] {
  const id = (s: string) => `${s}-${r.id}`;
  const source = id('basemap');
  const shown: FilterSpecification = ['<=', ['coalesce', ['get', 'min_zoom'], 0], ['+', ['zoom'], 0]] as FilterSpecification;
  const ROADS = ['highway', 'major_road', 'medium_road', 'minor_road'];
  const roadWidth = (scale: number): unknown => [
    'interpolate',
    ['exponential', 1.5],
    ['zoom'],
    6,
    ['match', ['get', 'kind'], 'highway', 0.8 * scale, 'major_road', 0.5 * scale, 0.2 * scale],
    12,
    ['match', ['get', 'kind'], 'highway', 3 * scale, 'major_road', 2.2 * scale, 'medium_road', 1.6 * scale, 1 * scale],
    16,
    ['match', ['get', 'kind'], 'highway', 10 * scale, 'major_road', 8 * scale, 'medium_road', 7 * scale, ['match', ['get', 'kind_detail'], 'service', 3 * scale, 5.5 * scale]],
  ];
  const label = (lid: string, layer: string, filter: FilterSpecification, minzoom: number, font: string[], color: string, line: boolean): LayerSpecification => ({
    id: id(lid),
    type: 'symbol',
    source,
    'source-layer': layer,
    filter,
    minzoom,
    layout: {
      ...(line ? { 'symbol-placement': 'line' as const } : {}),
      'text-field': LATIN_LABEL,
      'text-font': font,
      'text-size': 11,
      'text-max-width': 8,
    },
    paint: { 'text-color': color, 'text-halo-color': p.halo, 'text-halo-width': 1.4 },
  });
  return [
    { id: id('earth'), type: 'fill', source, 'source-layer': 'earth', paint: { 'fill-color': p.earth } },
    {
      id: id('landcover'),
      type: 'fill',
      source,
      'source-layer': 'landcover',
      paint: {
        'fill-color': ['match', ['get', 'kind'], ['forest', 'scrub'], p.forest, 'grassland', p.grass, ['barren', 'glacier'], p.rock, 'urban_area', p.residential, p.farm],
        'fill-opacity': 0.8,
      },
    },
    {
      id: id('landuse'),
      type: 'fill',
      source,
      'source-layer': 'landuse',
      filter: kindNotIn(['pedestrian', 'runway', 'taxiway', 'aerodrome', 'platform']),
      paint: {
        'fill-color': [
          'match',
          ['get', 'kind'],
          ['park', 'nature_reserve', 'national_park', 'protected_area', 'garden', 'golf_course', 'recreation_ground', 'pitch', 'playground', 'dog_park', 'zoo', 'cemetery'], p.park,
          ['wood', 'forest'], p.forest,
          ['grass', 'grassland', 'meadow', 'scrub', 'heath'], p.grass,
          ['farmland', 'farmyard', 'orchard', 'vineyard', 'allotments'], p.farm,
          ['wetland', 'marsh', 'swamp', 'bog'], p.wetland,
          ['beach', 'sand', 'bare_rock', 'scree', 'glacier'], p.rock,
          ['industrial', 'commercial', 'retail', 'railway', 'military', 'quarry', 'landfill', 'brownfield'], p.industrial,
          p.residential,
        ],
        'fill-opacity': ['match', ['get', 'kind'], ['national_park', 'protected_area', 'nature_reserve'], 0.35, 0.7],
      },
    },
    { id: id('water'), type: 'fill', source, 'source-layer': 'water', filter: ['==', ['geometry-type'], 'Polygon'], paint: { 'fill-color': p.water } },
    {
      id: id('waterway'),
      type: 'line',
      source,
      'source-layer': 'water',
      filter: ['==', ['geometry-type'], 'LineString'],
      paint: {
        'line-color': p.waterLine,
        'line-width': ['interpolate', ['linear'], ['zoom'], 8, ['match', ['get', 'kind'], 'river', 1, 0.3], 15, ['match', ['get', 'kind'], ['river', 'canal'], 4, 1.4]],
      },
    },
    {
      id: id('buildings'),
      type: 'fill',
      source,
      'source-layer': 'buildings',
      minzoom: 13,
      filter: kindIn(['building', 'building_part']),
      paint: { 'fill-color': p.building, 'fill-opacity': ['interpolate', ['linear'], ['zoom'], 13, 0.4, 15, 0.9] },
    },
    {
      id: id('boundaries'),
      type: 'line',
      source,
      'source-layer': 'boundaries',
      filter: kindIn(['country', 'region']),
      layout: { 'line-join': 'round' },
      paint: {
        'line-color': p.boundary,
        'line-width': ['interpolate', ['linear'], ['zoom'], 2, ['match', ['get', 'kind'], 'country', 0.7, 0.3], 12, ['match', ['get', 'kind'], 'country', 2, 1.2]],
        'line-dasharray': ['literal', [3, 2]],
        'line-opacity': ['match', ['get', 'kind'], 'country', 0.9, 0.6],
      },
    },
    {
      id: id('trails'),
      type: 'line',
      source,
      'source-layer': 'roads',
      filter: ['all', kindIn(['path']), shown] as FilterSpecification,
      minzoom: 12,
      paint: { 'line-color': p.trail, 'line-width': ['interpolate', ['linear'], ['zoom'], 12, 0.6, 16, 1.6], 'line-dasharray': [2, 1.5] },
    },
    {
      id: id('rail'),
      type: 'line',
      source,
      'source-layer': 'roads',
      filter: ['all', kindIn(['rail']), shown] as FilterSpecification,
      paint: { 'line-color': p.rail, 'line-width': ['interpolate', ['linear'], ['zoom'], 8, 0.5, 15, 1.5], 'line-dasharray': [3, 2] },
    },
    {
      id: id('road-casing'),
      type: 'line',
      source,
      'source-layer': 'roads',
      filter: ['all', kindIn(ROADS), shown] as FilterSpecification,
      minzoom: 10,
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': ['match', ['get', 'kind'], ['highway', 'major_road'], p.majorCasing, p.casing], 'line-width': roadWidth(1.35) as never },
    },
    {
      id: id('roads'),
      type: 'line',
      source,
      'source-layer': 'roads',
      filter: ['all', kindIn(ROADS), shown] as FilterSpecification,
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': ['match', ['get', 'kind'], 'highway', p.motorway, 'major_road', p.major, p.road], 'line-width': roadWidth(1) as never },
    },
    {
      id: id('road-labels'),
      type: 'symbol',
      source,
      'source-layer': 'roads',
      filter: ['all', kindIn(ROADS), shown] as FilterSpecification,
      minzoom: 13,
      layout: {
        'symbol-placement': 'line',
        // Latin names only (the glyphs on the stick), else the road number.
        'text-field': ['coalesce', ['get', 'name:en'], ['case', ['any', ['!', ['has', 'script']], ['==', ['get', 'script'], 'Latin']], ['get', 'name'], ['get', 'ref']], ['get', 'ref'], ''],
        'text-font': FONT,
        'text-size': 11,
      },
      paint: { 'text-color': p.textMuted, 'text-halo-color': p.halo, 'text-halo-width': 1.5 },
    },
    label('waterway-labels', 'water', ['all', ['has', 'name'], ['==', ['geometry-type'], 'LineString']] as FilterSpecification, 13, FONT_ITALIC, p.waterText, true),
    label('water-labels', 'water', ['all', ['==', ['geometry-type'], 'Point'], shown] as FilterSpecification, 0, FONT_ITALIC, p.waterText, false),
    ...circleLayers('pois', r.id, p, source, 'pois', p.poi, t.pois, ['all', kindIn(POI_KINDS), shown] as FilterSpecification),
    ...circleLayers('water-sources', r.id, p, source, 'pois', p.waterSource, t.water, ['all', kindIn(WATER_KINDS), shown] as FilterSpecification),
    ...circleLayers('shelters', r.id, p, source, 'pois', p.shelter, t.shelters, ['all', kindIn(['shelter']), shown] as FilterSpecification),
    ...circleLayers('hospitals', r.id, p, source, 'pois', p.hospital, t.hospitals, ['all', kindIn(['hospital']), shown] as FilterSpecification),
    label('peaks', 'pois', ['all', kindIn(['peak', 'volcano']), shown] as FilterSpecification, 10, FONT, p.contourText, false),
    {
      id: id('places'),
      type: 'symbol',
      source,
      'source-layer': 'places',
      filter: ['all', kindIn(['country', 'region', 'locality', 'macrohood', 'neighbourhood']), shown] as FilterSpecification,
      layout: {
        'text-field': LATIN_LABEL,
        'text-font': ['match', ['get', 'kind'], 'locality', ['literal', FONT_MEDIUM], ['literal', FONT]] as never,
        'text-size': [
          'match',
          ['get', 'kind'],
          'country', 13,
          'region', 11,
          ['macrohood', 'neighbourhood'], 11,
          ['interpolate', ['linear'], ['coalesce', ['get', 'population_rank'], 6], 6, 11, 15, 17],
        ],
        'text-transform': ['match', ['get', 'kind'], ['country', 'region', 'macrohood'], 'uppercase', 'none'],
        'text-letter-spacing': ['match', ['get', 'kind'], ['country', 'region', 'macrohood'], 0.08, 0],
        'text-max-width': 8,
        'symbol-sort-key': ['coalesce', ['get', 'sort_key'], 100],
      },
      paint: {
        'text-color': ['match', ['get', 'kind'], 'locality', p.text, p.textMuted],
        'text-halo-color': p.halo,
        'text-halo-width': 1.6,
      },
    },
  ];
}

/**
 * Drawing order: the world overview first, then the region add-ons (Protomaps,
 * street level), then our topo regions, so the most detailed map covers the others.
 * Add-ons with fewer zoom levels draw first (North America to z13 under a z15 state
 * or country, whatever their ids); add-ons with the same zoom keep the server's order.
 */
export function drawOrder(regions: MapRegion[]): MapRegion[] {
  const addon = (r: MapRegion) => !r.overview && r.schema === 'protomaps';
  const maxZoom = (r: MapRegion) => Math.max(0, ...r.layers.map((l) => l.max_zoom));
  const addons = regions.filter(addon).sort((a, b) => maxZoom(a) - maxZoom(b));
  return [...regions.filter((r) => r.overview), ...addons, ...regions.filter((r) => !r.overview && !addon(r))];
}

/** The whole style. Region layers in order, then pins, "I'm here", and the focus marker. */
export function buildStyle(input: StyleInput): StyleSpecification {
  const p = palette(input.theme);
  const sources: StyleSpecification['sources'] = {};
  for (const r of input.regions) {
    for (const l of r.layers) {
      const sid = `${l.kind}-${r.id}`;
      const url = pmtilesUrl(input.origin, l.url);
      if (l.kind === 'hillshade') {
        sources[sid] = { type: 'raster-dem', url, encoding: 'mapbox', tileSize: 256 };
      } else if (l.tile_type === 'mvt') {
        sources[sid] = { type: 'vector', url };
      }
    }
  }
  sources.pins = { type: 'geojson', data: input.pins };
  sources.here = { type: 'geojson', data: input.here };
  sources.focus = { type: 'geojson', data: input.focus };
  sources.route = { type: 'geojson', data: input.route ?? EMPTY };
  sources.ruler = { type: 'geojson', data: input.ruler ?? EMPTY };

  const layers: LayerSpecification[] = [{ id: 'background', type: 'background', paint: { 'background-color': p.nodata } }];
  for (const r of drawOrder(input.regions)) {
    layers.push(...(r.schema === 'protomaps' ? protomapsLayers(r, p, input.toggles) : regionLayers(r, p, input.toggles)));
  }
  layers.push(
    {
      id: 'route-casing',
      type: 'line',
      source: 'route',
      filter: ['==', ['geometry-type'], 'LineString'],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': p.halo, 'line-width': 9, 'line-opacity': 0.9 },
    },
    {
      id: 'route-line',
      type: 'line',
      source: 'route',
      filter: ['==', ['geometry-type'], 'LineString'],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': p.route, 'line-width': 5 },
    },
    {
      id: 'route-points',
      type: 'circle',
      source: 'route',
      filter: ['==', ['geometry-type'], 'Point'],
      paint: {
        'circle-radius': ['match', ['get', 'role'], 'step', 5, 7],
        'circle-color': ['match', ['get', 'role'], 'start', p.halo, p.route],
        'circle-stroke-color': p.route,
        'circle-stroke-width': 3,
      },
    },
    {
      id: 'ruler-line',
      type: 'line',
      source: 'ruler',
      filter: ['==', ['geometry-type'], 'LineString'],
      layout: { 'line-cap': 'round', 'line-join': 'round' },
      paint: { 'line-color': p.ruler, 'line-width': 2.5, 'line-dasharray': [2, 1.5] },
    },
    {
      id: 'ruler-points',
      type: 'circle',
      source: 'ruler',
      filter: ['==', ['geometry-type'], 'Point'],
      paint: { 'circle-radius': 5, 'circle-color': p.halo, 'circle-stroke-color': p.ruler, 'circle-stroke-width': 2.5 },
    },
    {
      id: 'ruler-labels',
      type: 'symbol',
      source: 'ruler',
      filter: ['==', ['geometry-type'], 'Point'],
      layout: {
        'text-field': ['get', 'label'],
        'text-font': FONT_MEDIUM,
        'text-size': 12,
        'text-offset': [0, -1.3],
        'text-anchor': 'bottom',
        'text-allow-overlap': true,
      },
      paint: { 'text-color': p.ruler, 'text-halo-color': p.halo, 'text-halo-width': 2 },
    },
    {
      id: 'focus',
      type: 'circle',
      source: 'focus',
      paint: { 'circle-radius': 9, 'circle-color': 'rgba(0,0,0,0)', 'circle-stroke-color': p.pin, 'circle-stroke-width': 3 },
    },
    {
      id: 'focus-label',
      type: 'symbol',
      source: 'focus',
      layout: { 'text-field': ['get', 'name'], 'text-font': FONT_MEDIUM, 'text-size': 13, 'text-offset': [0, 1.2], 'text-anchor': 'top' },
      paint: { 'text-color': p.text, 'text-halo-color': p.halo, 'text-halo-width': 2 },
    },
    {
      id: 'pins',
      type: 'circle',
      source: 'pins',
      layout: { visibility: vis(input.toggles.pins) },
      paint: { 'circle-radius': 7, 'circle-color': p.pin, 'circle-stroke-color': p.halo, 'circle-stroke-width': 2 },
    },
    {
      id: 'pins-label',
      type: 'symbol',
      source: 'pins',
      layout: {
        visibility: vis(input.toggles.pins),
        'text-field': ['get', 'name'],
        'text-font': FONT_MEDIUM,
        'text-size': 12,
        'text-offset': [0, 1],
        'text-anchor': 'top',
        'text-optional': true,
      },
      paint: { 'text-color': p.pin, 'text-halo-color': p.halo, 'text-halo-width': 1.8 },
    },
    {
      id: 'here',
      type: 'circle',
      source: 'here',
      paint: {
        'circle-radius': 8,
        'circle-color': p.here,
        'circle-stroke-color': p.halo,
        'circle-stroke-width': 3,
      },
    },
    {
      id: 'here-label',
      type: 'symbol',
      source: 'here',
      layout: { 'text-field': 'I’m here', 'text-font': FONT_MEDIUM, 'text-size': 12, 'text-offset': [0, 1.1], 'text-anchor': 'top' },
      paint: { 'text-color': p.here, 'text-halo-color': p.halo, 'text-halo-width': 2 },
    },
  );
  return {
    version: 8,
    name: 'Prep Stick offline',
    glyphs: glyphsUrl(input.origin, input.basePath),
    sources,
    layers,
  };
}

/** Every layer id controlled by a toggle (for switching without rebuilding the style). */
export function toggleLayerIds(regions: MapRegion[], toggle: ToggleId): string[] {
  const names: Record<ToggleId, string[]> = {
    hillshade: ['hillshade'],
    contours: ['contours', 'contour-labels'],
    flood: ['flood'],
    shelters: ['shelters', 'shelters-label'],
    hospitals: ['hospitals', 'hospitals-label'],
    water: ['water-sources', 'water-sources-label'],
    pois: ['pois', 'pois-label'],
    pins: [],
  };
  if (toggle === 'pins') return ['pins', 'pins-label'];
  return regions.flatMap((r) => names[toggle].map((n) => `${n}-${r.id}`));
}
