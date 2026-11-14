import { describe, expect, it } from 'vitest';
import { mergePlaces, offRoadNotes, parsePoint, placeHref, placeLinkText, routeHref, routeQuery, routeSummary, stepDistance, ROUTE_NOTICE, type RouteResponse } from './directions';
import { mapHref, parseHash } from './links';

const route: RouteResponse = {
  region: 'buncombe-nc',
  profile: 'car',
  distance_m: 6780,
  time_s: 720,
  line: [
    [-82.55, 35.6],
    [-82.54, 35.61],
  ],
  steps: [
    { instruction: 'Head east on Main Street', road: 'Main Street', maneuver: 'depart', modifier: null, distance_m: 900, time_s: 90, lat: 35.6, lon: -82.55 },
    { instruction: 'Arrive at your destination', road: '', maneuver: 'arrive', modifier: null, distance_m: 0, time_s: 0, lat: 35.61, lon: -82.54 },
  ],
  start: { lat: 35.6, lon: -82.55, dist_m: 5 },
  end: { lat: 35.61, lon: -82.54, dist_m: 250 },
  notice: ROUTE_NOTICE,
};

describe('directions', () => {
  it('summarises a route', () => {
    expect(routeSummary(route)).toBe('4.21 mi (6.78 km), about 12 min by car');
    expect(routeSummary({ ...route, profile: 'foot', time_s: 5400 })).toBe('4.21 mi (6.78 km), about 1 h 30 min on foot');
    expect(stepDistance(route.steps[0])).toBe('0.56 mi (0.90 km)');
    expect(stepDistance(route.steps[1])).toBe('');
  });

  it('says when a picked point is off the road', () => {
    expect(offRoadNotes(route)).toEqual(['The destination is 0.16 mi (0.25 km) from the nearest road on the map.']);
  });

  it('builds queries and links, and reads them back', () => {
    const from = { lat: 35.6, lon: -82.55, label: 'I’m here' };
    const to = { lat: 35.5776, lon: -82.549, label: 'Mission Hospital' };
    expect(routeQuery(from, to, 'foot')).toBe('from=35.60000,-82.55000&to=35.57760,-82.54900&profile=foot');
    const href = routeHref(from, to, 'car');
    const r = parseHash(href);
    expect(r.name).toBe('map');
    if (r.name !== 'map') return;
    expect(r.route).toEqual({ from, to, profile: 'car' });
    expect(r.lat).toBeNull();
    // Bad points: no route.
    const bad = parseHash('#/map?from=95,0&to=35.6,-82.5');
    expect(bad.name === 'map' && bad.route).toBeFalsy();
    expect(parsePoint('35.6,-82.55')).toEqual({ lat: 35.6, lon: -82.55 });
    expect(parsePoint('x,1')).toBeNull();
    expect(parsePoint(null)).toBeNull();
  });

  it('keeps the closure notice plain', () => {
    expect(ROUTE_NOTICE).toContain('closed or damaged');
    expect(ROUTE_NOTICE).not.toMatch(/[–—]/);
  });

  it('links a get_directions answer to its route, other places to the place', () => {
    const place = { name: 'Mission Hospital', kind: 'hospital', lat: 35.5776, lon: -82.549, zoom: 14 };
    expect(placeLinkText(place)).toBe('Show Mission Hospital on the map');
    expect(placeHref(place, mapHref)).toBe(mapHref({ lat: 35.5776, lon: -82.549, zoom: 14, label: 'Mission Hospital' }));
    const routed = {
      ...place,
      route: {
        from: [35.6, -82.55] as [number, number],
        from_name: 'I’m here',
        to: [35.5776, -82.549] as [number, number],
        profile: 'foot' as const,
        distance_m: 3000,
        time_s: 2200,
      },
    };
    expect(placeLinkText(routed)).toBe('Show the route to Mission Hospital on the map');
    // find_place then get_directions to the same place: one link, the route.
    expect(mergePlaces([place, routed])).toEqual([routed]);
    expect(mergePlaces([routed, place])).toEqual([routed]);
    const other = { ...place, name: 'VA Medical Center', lat: 35.58 };
    expect(mergePlaces([place, other, routed])).toEqual([routed, other]);
    const r = parseHash(placeHref(routed, mapHref));
    expect(r.name === 'map' && r.route).toEqual({
      from: { lat: 35.6, lon: -82.55, label: 'I’m here' },
      to: { lat: 35.5776, lon: -82.549, label: 'Mission Hospital' },
      profile: 'foot',
    });
  });
});
