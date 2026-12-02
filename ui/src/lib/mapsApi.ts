// Map endpoints (docs/api.md "Maps"). Kept apart from api.ts so the map code
// loads only with the map page.

import { ApiError } from './api';
import type { Here, MapPacks, Pin, PinFile, Place, SpotResponse } from './types';
import { routeQuery, type Profile, type RouteResponse } from './directions';

async function call<T>(method: string, path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  const init: RequestInit = { method, credentials: 'same-origin', signal, headers: {} };
  if (body !== undefined) {
    init.body = JSON.stringify(body);
    (init.headers as Record<string, string>)['Content-Type'] = 'application/json';
  }
  const res = await fetch(path, init);
  if (!res.ok) {
    let code = 'http_' + res.status;
    let message = res.statusText || 'Request failed';
    try {
      const j = await res.json();
      if (j?.error) {
        code = j.error.code ?? code;
        message = j.error.message ?? message;
      }
    } catch {
      // not JSON
    }
    if (res.status === 401) message = 'This tab lost its session. Open Prep Stick again from its launcher.';
    throw new ApiError(res.status, code, message);
  }
  if (res.status === 204) return undefined as T;
  const text = await res.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

const enc = encodeURIComponent;

export const mapsApi = {
  packs: () => call<MapPacks>('GET', '/api/maps'),
  places: (q: string, near?: { lat: number; lon: number }, limit = 8, signal?: AbortSignal) =>
    call<Place[]>(
      'GET',
      `/api/maps/places?q=${enc(q)}&limit=${limit}` + (near ? `&lat=${near.lat.toFixed(5)}&lon=${near.lon.toFixed(5)}` : ''),
      undefined,
      signal,
    ),
  spot: (lat: number, lon: number) => call<SpotResponse>('GET', `/api/maps/spot?lat=${lat.toFixed(6)}&lon=${lon.toFixed(6)}`),
  route: (from: { lat: number; lon: number }, to: { lat: number; lon: number }, profile: Profile, signal?: AbortSignal) =>
    call<RouteResponse>('GET', `/api/maps/route?${routeQuery(from, to, profile)}`, undefined, signal),
  pins: () => call<PinFile>('GET', '/api/maps/pins'),
  addPin: (p: { name: string; note?: string; lat: number; lon: number }) => call<Pin>('POST', '/api/maps/pins', p),
  updatePin: (id: string, p: Partial<{ name: string; note: string; lat: number; lon: number }>) =>
    call<Pin>('PATCH', `/api/maps/pins/${enc(id)}`, p),
  deletePin: (id: string) => call<void>('DELETE', `/api/maps/pins/${enc(id)}`),
  setHere: (lat: number, lon: number) => call<Here>('PUT', '/api/maps/here', { lat, lon }),
  clearHere: () => call<void>('DELETE', '/api/maps/here'),
};
