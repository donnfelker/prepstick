import { describe, expect, it } from 'vitest';
import { decodeTerrainRgb, ElevationSampler, formatElevation, tilePixel } from './elevation';
import { buildStyle, DEFAULT_TOGGLES, drawOrder, glyphsUrl, LATIN_LABEL, pmtilesUrl, toggleLayerIds } from './mapstyle';
import { mapHref, parseHash } from './links';
import type { MapRegion } from './types';
import type { FeatureCollection } from 'geojson';
import { validateStyleMin } from '@maplibre/maplibre-gl-style-spec';

const region: MapRegion = {
  id: 'test',
  name: 'Test County',
  built: '2026-11-05',
  bounds: [-82.9, 35.4, -82.2, 35.9],
  center: [-82.55, 35.65],
  gazetteer: null,
  size_bytes: 1,
  attribution: ['© OpenStreetMap contributors'],
  layers: ['basemap', 'hillshade', 'contours', 'overlays'].map((kind) => ({
    kind,
    file: `${kind}-test.pmtiles`,
    url: `/maps/${kind}-test.pmtiles`,
    size_bytes: 1,
    min_zoom: 0,
    max_zoom: 13,
    tile_type: kind === 'hillshade' ? 'png' : 'mvt',
    bounds: [-82.9, 35.4, -82.2, 35.9] as [number, number, number, number],
  })),
};

const empty = { type: 'FeatureCollection' as const, features: [] };

describe('terrain-rgb', () => {
  it('decodes heights', () => {
    expect(decodeTerrainRgb(1, 134, 160)).toBeCloseTo(0, 5);
    expect(formatElevation(2037)).toBe('6,683 ft (2,037 m)');
  });
  it('finds the tile and pixel', () => {
    const t = tilePixel(-82.5515, 35.5951, 13);
    expect([t.x, t.y]).toEqual([2217, 3228]);
    expect(t.px).toBeGreaterThanOrEqual(0);
    expect(t.px).toBeLessThan(256);
  });
  it('returns null outside the data', async () => {
    const s = new ElevationSampler({ getZxy: async () => undefined }, 5, 13, [-82.9, 35.4, -82.2, 35.9]);
    expect(await s.at(0, 0, 12)).toBeNull();
    expect(await s.at(-82.5, 35.6, 12)).toBeNull();
  });
});

describe('map style', () => {
  const style = buildStyle({
    origin: 'http://127.0.0.1:4321',
    basePath: '/',
    regions: [region],
    theme: 'light',
    toggles: { ...DEFAULT_TOGGLES, flood: false },
    pins: empty,
    here: empty,
    focus: empty,
  });

  it('only points at this server', () => {
    const json = JSON.stringify(style);
    const urls = json.match(/[a-z]+:\/\/[^"]+/g) ?? [];
    expect(urls.length).toBeGreaterThan(0);
    for (const u of urls) {
      expect(u.startsWith('pmtiles://http://127.0.0.1:4321/maps/') || u.startsWith('http://127.0.0.1:4321/glyphs/')).toBe(true);
    }
    expect(style.sprite).toBeUndefined();
    expect(style.glyphs).toBe(glyphsUrl('http://127.0.0.1:4321', '/'));
  });

  it('passes the MapLibre style validator', () => {
    expect(validateStyleMin(style).map((e) => e.message)).toEqual([]);
  });

  it('draws the world overview first, in the Protomaps schema, with Latin labels', () => {
    const world: MapRegion = {
      ...region,
      id: 'world',
      name: 'World overview',
      bounds: [-180, -85.05, 180, 85.05],
      schema: 'protomaps',
      overview: true,
      layers: [{ ...region.layers[0], file: 'basemap-world.pmtiles', url: '/maps/basemap-world.pmtiles', max_zoom: 8, bounds: [-180, -85.05, 180, 85.05] }],
    };
    const s = buildStyle({
      origin: 'http://127.0.0.1:4321',
      basePath: '/',
      regions: [region, world],
      theme: 'dark',
      toggles: DEFAULT_TOGGLES,
      pins: empty,
      here: empty,
      focus: empty,
    });
    expect(validateStyleMin(s).map((e) => e.message)).toEqual([]);
    const ids = s.layers.map((l) => l.id);
    expect(ids.indexOf('earth-world')).toBeLessThan(ids.indexOf('earth-test'));
    expect(ids.indexOf('places-world')).toBeLessThan(ids.indexOf('earth-test'));
    expect(ids).toContain('boundaries-world');
    expect(ids).not.toContain('hillshade-world');
    const places = s.layers.find((l) => l.id === 'places-world') as { layout: Record<string, unknown> };
    expect(places.layout['text-field']).toEqual(LATIN_LABEL);
    expect(drawOrder([region, world]).map((r) => r.id)).toEqual(['world', 'test']);
    // Toggles name only layers that exist or are skipped by the page.
    expect(toggleLayerIds([region, world], 'hillshade')).toContain('hillshade-test');
  });

  it('draws region add-ons between the world overview and the topo regions', () => {
    const world: MapRegion = {
      ...region,
      id: 'world',
      schema: 'protomaps',
      overview: true,
      layers: [{ ...region.layers[0], file: 'basemap-world.pmtiles', url: '/maps/basemap-world.pmtiles', max_zoom: 8 }],
    };
    const addon = (id: string): MapRegion => ({
      ...region,
      id,
      name: id,
      schema: 'protomaps',
      overview: false,
      layers: [{ ...region.layers[0], file: `basemap-${id}.pmtiles`, url: `/maps/basemap-${id}.pmtiles`, max_zoom: 15 }],
    });
    const regions = [region, addon('us-nc'), world, addon('new-zealand')];
    expect(drawOrder(regions).map((r) => r.id)).toEqual(['world', 'us-nc', 'new-zealand', 'test']);
    // North America (z13) goes under every z15 add-on, whatever the ids say.
    const na: MapRegion = { ...addon('north-america'), layers: [{ ...addon('north-america').layers[0], max_zoom: 13 }] };
    expect(drawOrder([addon('caribbean'), region, na, world, addon('us-nc')]).map((r) => r.id)).toEqual([
      'world',
      'north-america',
      'caribbean',
      'us-nc',
      'test',
    ]);
    const s = buildStyle({
      origin: 'http://127.0.0.1:4321',
      basePath: '/',
      regions,
      theme: 'light',
      toggles: { ...DEFAULT_TOGGLES, hospitals: false },
      pins: empty,
      here: empty,
      focus: empty,
    });
    expect(validateStyleMin(s).map((e) => e.message)).toEqual([]);
    const ids = s.layers.map((l) => l.id);
    expect(ids.indexOf('earth-us-nc')).toBeGreaterThan(ids.indexOf('places-world'));
    expect(ids.indexOf('places-new-zealand')).toBeLessThan(ids.indexOf('earth-test'));
    for (const l of ['buildings', 'road-casing', 'road-labels', 'trails', 'rail', 'peaks', 'hospitals', 'water-sources', 'shelters', 'pois']) {
      expect(ids).toContain(`${l}-us-nc`);
    }
    // The overview keeps its short list: no buildings or street names.
    expect(ids).not.toContain('buildings-world');
    expect(ids).not.toContain('road-labels-world');
    // Point toggles reach the add-on layers.
    for (const t of ['hospitals', 'water', 'shelters', 'pois'] as const) {
      for (const lid of toggleLayerIds([addon('us-nc')], t)) expect(ids).toContain(lid);
    }
    const hosp = s.layers.find((l) => l.id === 'hospitals-us-nc');
    expect(hosp?.layout).toMatchObject({ visibility: 'none' });
    const places = s.layers.find((l) => l.id === 'places-us-nc') as { layout: Record<string, unknown> };
    expect(places.layout['text-field']).toEqual(LATIN_LABEL);
    expect(s.sources['basemap-new-zealand']).toMatchObject({ type: 'vector', url: pmtilesUrl('http://127.0.0.1:4321', '/maps/basemap-new-zealand.pmtiles') });
  });

  it('wires sources and toggles', () => {
    expect(style.sources['hillshade-test']).toMatchObject({ type: 'raster-dem', encoding: 'mapbox' });
    expect(style.sources['basemap-test']).toMatchObject({ type: 'vector', url: pmtilesUrl('http://127.0.0.1:4321', '/maps/basemap-test.pmtiles') });
    const flood = style.layers.find((l) => l.id === 'flood-test');
    expect(flood?.layout).toMatchObject({ visibility: 'none' });
    const ids = new Set(style.layers.map((l) => l.id));
    for (const t of ['hillshade', 'contours', 'flood', 'shelters', 'hospitals', 'water', 'pois', 'pins'] as const) {
      for (const id of toggleLayerIds([region], t)) expect(ids.has(id)).toBe(true);
    }
    expect(ids.has('pins') && ids.has('here') && ids.has('focus')).toBe(true);
  });

  it('draws the ruler and the route above the map and below the pins', () => {
    const ruler: FeatureCollection = {
      type: 'FeatureCollection',
      features: [
        { type: 'Feature', geometry: { type: 'LineString', coordinates: [[-82.55, 35.6], [-82.54, 35.6]] }, properties: {} },
        { type: 'Feature', geometry: { type: 'Point', coordinates: [-82.54, 35.6] }, properties: { label: '0.56 mi (0.90 km)' } },
      ],
    };
    const s = buildStyle({
      origin: 'http://127.0.0.1:4321',
      basePath: '/',
      regions: [region],
      theme: 'light',
      toggles: DEFAULT_TOGGLES,
      pins: empty,
      here: empty,
      focus: empty,
      ruler,
      route: empty,
    });
    expect(validateStyleMin(s).map((e) => e.message)).toEqual([]);
    expect(s.sources.ruler).toMatchObject({ type: 'geojson', data: ruler });
    // Without them, the sources still exist (empty) so the page can fill them later.
    expect(style.sources.ruler).toMatchObject({ type: 'geojson' });
    expect(style.sources.route).toMatchObject({ type: 'geojson' });
    const order = s.layers.map((l) => l.id);
    for (const id of ['route-line', 'ruler-line', 'ruler-labels']) {
      expect(order.indexOf(id)).toBeGreaterThan(order.indexOf('roads-test'));
      expect(order.indexOf(id)).toBeLessThan(order.indexOf('pins'));
    }
  });

  it('builds a dark style too', () => {
    const dark = buildStyle({
      origin: 'http://127.0.0.1:1',
      basePath: '/',
      regions: [region],
      theme: 'dark',
      toggles: DEFAULT_TOGGLES,
      pins: empty,
      here: empty,
      focus: empty,
    });
    const bg = dark.layers[0] as unknown as { paint: Record<string, string> };
    expect(bg.paint['background-color']).not.toBe((style.layers[0] as unknown as { paint: Record<string, string> }).paint['background-color']);
  });
});

describe('map route', () => {
  it('parses and builds map links', () => {
    expect(parseHash('#/map')).toEqual({ name: 'map', lat: null, lon: null, zoom: null, label: '' });
    const href = mapHref({ lat: 35.5776, lon: -82.549, zoom: 14, label: 'Mission Hospital' });
    expect(parseHash(href)).toEqual({ name: 'map', lat: 35.5776, lon: -82.549, zoom: 14, label: 'Mission Hospital' });
    expect(parseHash('#/map?lat=999&lon=1')).toMatchObject({ lat: null, lon: null });
  });
});
