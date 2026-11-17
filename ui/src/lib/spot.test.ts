import { describe, expect, it } from 'vitest';
import type { Polygon, MultiPolygon } from 'geojson';
import { farAndWhere, floodLabel, polygonContains, spotFactLines, spotMessage, WORLD_ONLY_NOTICE, type SpotFacts } from './spot';
import type { NearPlace } from './types';

const near = (name: string, kind: string, km: number, direction: string): NearPlace => ({
  name,
  kind,
  lat: 35.6,
  lon: -82.55,
  distance_km: km,
  direction,
});

const facts: SpotFacts = {
  lat: 35.595123,
  lon: -82.551234,
  elevationM: 650,
  flood: [floodLabel('1pct', 'AE')],
  areas: ['Lake Julian (water)'],
  marked: [],
  spot: {
    lat: 35.595123,
    lon: -82.551234,
    region: 'Buncombe County, NC',
    nearby: [near('Asheville', 'city', 0.4, 'north'), near('Pack Library', 'library', 0.2, 'east')],
    nearest: {
      settlement: near('Asheville', 'city', 0.4, 'north'),
      hospital: near('Mission Hospital', 'hospital', 2.6, 'south'),
      shelter: near('Asheville High School', 'shelter', 1.0, 'west'),
      drinking_water: near('Fountain', 'drinking_water', 0.05, 'east'),
    },
  },
};

describe('ask about this spot', () => {
  it('tests points against polygons with holes', () => {
    const square: Polygon = {
      type: 'Polygon',
      coordinates: [
        [
          [0, 0],
          [10, 0],
          [10, 10],
          [0, 10],
          [0, 0],
        ],
        [
          [4, 4],
          [6, 4],
          [6, 6],
          [4, 6],
          [4, 4],
        ],
      ],
    };
    expect(polygonContains(square, 2, 2)).toBe(true);
    expect(polygonContains(square, 5, 5)).toBe(false);
    expect(polygonContains(square, 11, 5)).toBe(false);
    const multi: MultiPolygon = { type: 'MultiPolygon', coordinates: [square.coordinates, [[[20, 20], [21, 20], [21, 21], [20, 20]]]] };
    expect(polygonContains(multi, 20.8, 20.2)).toBe(true);
    expect(polygonContains({ type: 'Point', coordinates: [1, 1] }, 1, 1)).toBe(false);
  });

  it('lists the facts in plain words', () => {
    const lines = spotFactLines(facts);
    expect(lines[0]).toBe('Location: 35.59512, -82.55123 (Buncombe County, NC)');
    expect(lines[1]).toBe('Elevation: about 2,133 ft (650 m)');
    expect(lines[2]).toContain('inside a FEMA 1% annual chance flood zone');
    expect(lines[2]).toContain('zone AE');
    expect(lines[2]).toContain('can be out of date');
    expect(lines).toContain('Inside: Lake Julian (water)');
    expect(lines).toContain('Nearest town or place: Asheville (city), 0.2 mi north');
    expect(lines).toContain('Nearest hospital: Mission Hospital, 1.6 mi south');
    expect(lines).toContain('Nearest shelter site (listed; may not be open): Asheville High School, 0.6 mi west');
    expect(lines).toContain('Nearest drinking water (as mapped): Fountain, 50 m east');
    // Asheville is listed once, as the nearest settlement.
    expect(lines.at(-1)).toBe('Other places nearby: Pack Library (library), 0.1 mi east');
    expect(lines.join('\n')).not.toMatch(/[–—]/);
  });

  it('says when the flood layer was not checked or shows nothing', () => {
    expect(spotFactLines({ ...facts, flood: null })[2]).toBe('Flood zones: not checked (no flood layer here)');
    expect(spotFactLines({ ...facts, flood: [] })[2]).toContain('not inside a mapped FEMA flood zone');
    expect(spotFactLines({ ...facts, elevationM: null, spot: null })[1]).toBe('Elevation: no elevation data here');
  });

  it('says when the spot is outside the map region', () => {
    const far: SpotFacts = {
      ...facts,
      lat: 40.7,
      lon: -74,
      spot: { lat: 40.7, lon: -74, region: null, outside_region: true, nearby: [], nearest: {} },
    };
    const lines = spotFactLines(far);
    expect(lines[1]).toBe('Map region: this spot is outside the offline map on this stick, so no places are listed for it');
    expect(lines.some((l) => l.startsWith('Nearest'))).toBe(false);
  });

  it('says when only the world map covers the spot', () => {
    const paris = near('Paris', 'city', 0.74, 'south');
    const world: SpotFacts = {
      ...facts,
      lat: 48.86,
      lon: 2.35,
      elevationM: null,
      flood: null,
      areas: [],
      marked: [],
      spot: {
        lat: 48.86,
        lon: 2.35,
        region: null,
        outside_region: true,
        overview: true,
        notice: WORLD_ONLY_NOTICE,
        nearby: [paris],
        nearest: { settlement: paris },
      },
    };
    const lines = spotFactLines(world);
    expect(lines[1]).toBe(`Map region: ${WORLD_ONLY_NOTICE} No hospitals, shelters, water sources, or flood zones are mapped here`);
    expect(lines[3]).toBe('Flood zones: not checked (no flood map here)');
    expect(lines.some((l) => l.startsWith('Nearest town or place: Paris (city)'))).toBe(true);
    expect(lines.some((l) => l.includes('not inside a mapped FEMA flood zone'))).toBe(false);
  });

  it('passes on a note about a sparse place list', () => {
    const note = 'The place list for Ireland has few or no hospitals, pharmacies, or shelters (the map may still draw them), so one listed far away may not be the nearest.';
    const lines = spotFactLines({ ...facts, spot: { ...facts.spot!, notice: note } });
    expect(lines[1]).toBe(`Map region: ${note}`);
  });

  it('puts the question first and the facts after', () => {
    const m = spotMessage(facts, '  Is this a safe place to camp?  ');
    const lines = m.split('\n');
    expect(lines[0]).toBe('Is this a safe place to camp?');
    expect(lines[2]).toContain('Map facts for this spot');
    expect(lines[3]).toBe('- Location: 35.59512, -82.55123 (Buncombe County, NC)');
    expect(spotMessage(facts, '').split('\n')[0]).toBe('What should I know about this spot?');
    expect(farAndWhere(near('X', 'town', 16.09, 'east'))).toBe('10.0 mi east');
  });
});
