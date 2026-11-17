<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import {
    Map as MlMap,
    NavigationControl,
    Popup,
    ScaleControl,
    addProtocol,
    setWorkerUrl,
    type GeoJSONSource,
    type MapMouseEvent,
    type MapTouchEvent,
  } from 'maplibre-gl';
  import 'maplibre-gl/dist/maplibre-gl.css';
  import workerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?url';
  import { PMTiles, Protocol } from 'pmtiles';
  import type { Feature, FeatureCollection } from 'geojson';
  import { mapsApi } from '../lib/mapsApi';
  import { api } from '../lib/api';
  import { app, navigate } from '../lib/app.svelte';
  import { pending } from '../lib/chat.svelte';
  import {
    DEFAULT_SPOT_QUESTION,
    floodLabel,
    kindLabel,
    polygonContains,
    spotFactLines,
    spotMessage,
    type SpotFacts,
  } from '../lib/spot';
  import type { MapFocus } from '../lib/links';
  import type { Here, MapRegion, Pin, Place } from '../lib/types';
  import {
    DEFAULT_TOGGLES,
    TOGGLES,
    buildStyle,
    toggleLayerIds,
    type MapTheme,
    type ToggleId,
    type Toggles,
  } from '../lib/mapstyle';
  import { ElevationSampler, formatElevation } from '../lib/elevation';
  import PlaceField from '../components/PlaceField.svelte';
  import {
    ROUTE_NOTICE,
    offRoadNotes,
    routeSummary,
    stepDistance,
    type Endpoint,
    type Profile,
    type RouteResponse,
  } from '../lib/directions';
  import { distanceM, formatDistance, pathLengthM, type LonLat } from '../lib/measure';

  let { focus }: { focus: MapFocus } = $props();

  const TOGGLES_KEY = 'prepstick.map.toggles';

  let container = $state<HTMLDivElement>();
  let map: MlMap | null = null;
  let regions = $state<MapRegion[]>([]);
  let loaded = $state(false);
  let loadError = $state<string | null>(null);
  let pins = $state<Pin[]>([]);
  let here = $state<Here | null>(null);
  let toggles = $state<Toggles>(loadToggles());
  let panel = $state<'layers' | 'pins' | 'spot' | 'directions' | null>(null);
  let mode = $state<'pin' | 'here' | null>(null);
  let draft = $state<{ lat: number; lon: number; name: string; note: string } | null>(null);
  let actionError = $state<string | null>(null);
  let readout = $state<{ lat: number; lon: number; elevation: number | null } | null>(null);
  let query = $state('');
  let results = $state<Place[]>([]);
  let searching = $state(false);
  let focusPoint = $state<{ lat: number; lon: number; name: string } | null>(null);
  let theme = $state<MapTheme>(currentTheme());
  // Ruler: points tapped while measuring, [lon, lat].
  let measuring = $state(false);
  let ruler = $state<LonLat[]>([]);
  const rulerTotal = $derived(pathLengthM(ruler));
  // Directions.
  let dirFrom = $state<Endpoint | null>(null);
  let dirTo = $state<Endpoint | null>(null);
  let dirProfile = $state<Profile>('car');
  let route = $state<RouteResponse | null>(null);
  let routing = $state(false);
  let routeError = $state<string | null>(null);
  let picking = $state<'from' | 'to' | null>(null);
  let stepIndex = $state<number | null>(null);
  let routeAbort: AbortController | null = null;
  const hasRoads = $derived(regions.some((r) => !!r.roads));
  // "Ask about this spot".
  let spotFacts = $state<SpotFacts | null>(null);
  let spotLoading = $state(false);
  let spotError = $state<string | null>(null);
  let spotQuestion = $state(DEFAULT_SPOT_QUESTION);
  let asking = $state(false);
  // Long press on touch screens opens the same menu as a right click.
  let pressTimer: ReturnType<typeof setTimeout> | undefined;
  let pressStart: { x: number; y: number } | null = null;
  let lastMenuAt = 0;
  let suppressClickUntil = 0;

  let samplers: { bounds: [number, number, number, number]; sampler: ElevationSampler }[] = [];
  let popup: Popup | null = null;
  let observer: MutationObserver | null = null;
  let media: MediaQueryList | null = null;
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let searchAbort: AbortController | null = null;
  let moveTimer: ReturnType<typeof setTimeout> | undefined;

  // One pmtiles protocol for the page's lifetime.
  const protocol = new Protocol();
  let protocolAdded = false;

  function loadToggles(): Toggles {
    try {
      const raw = localStorage.getItem(TOGGLES_KEY);
      if (raw) return { ...DEFAULT_TOGGLES, ...JSON.parse(raw) };
    } catch {
      // storage unavailable
    }
    return { ...DEFAULT_TOGGLES };
  }

  function currentTheme(): MapTheme {
    const t = document.documentElement.dataset.theme;
    if (t === 'dark' || t === 'light') return t;
    if (t !== 'system') return 'dark';
    return window.matchMedia?.('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }

  const point = (lon: number, lat: number, props: Record<string, unknown>): Feature => ({
    type: 'Feature',
    geometry: { type: 'Point', coordinates: [lon, lat] },
    properties: props,
  });
  const fc = (features: Feature[]): FeatureCollection => ({ type: 'FeatureCollection', features });

  function pinsData() {
    return fc(pins.map((p) => point(p.lon, p.lat, { id: p.id, name: p.name, note: p.note })));
  }
  function hereData() {
    return fc(here ? [point(here.lon, here.lat, {})] : []);
  }
  function focusData() {
    return fc(focusPoint ? [point(focusPoint.lon, focusPoint.lat, { name: focusPoint.name })] : []);
  }

  function rulerData() {
    const features: Feature[] = [];
    if (ruler.length > 1) {
      features.push({ type: 'Feature', geometry: { type: 'LineString', coordinates: ruler }, properties: {} });
    }
    let total = 0;
    ruler.forEach((p, i) => {
      if (i > 0) total += distanceM(ruler[i - 1], p);
      features.push(point(p[0], p[1], { label: i === 0 ? '' : formatDistance(total) }));
    });
    return fc(features);
  }

  function routeData() {
    const features: Feature[] = [];
    if (route) {
      features.push({ type: 'Feature', geometry: { type: 'LineString', coordinates: route.line }, properties: {} });
      const first = route.line[0];
      const last = route.line[route.line.length - 1];
      if (first) features.push(point(first[0], first[1], { role: 'start' }));
      if (last) features.push(point(last[0], last[1], { role: 'end' }));
      const s = stepIndex !== null ? route.steps[stepIndex] : null;
      if (s) features.push(point(s.lon, s.lat, { role: 'step' }));
    } else {
      if (dirFrom) features.push(point(dirFrom.lon, dirFrom.lat, { role: 'start' }));
      if (dirTo) features.push(point(dirTo.lon, dirTo.lat, { role: 'end' }));
    }
    return fc(features);
  }

  function openDirections() {
    setMeasuring(false);
    mode = null;
    draft = null;
    panel = 'directions';
  }

  function setEnd(which: 'from' | 'to', e: Endpoint | null) {
    if (which === 'from') dirFrom = e;
    else dirTo = e;
    picking = null;
    route = null;
    stepIndex = null;
    routeError = null;
    setData('route', routeData());
    if (dirFrom && dirTo) void getRoute();
  }

  function swapEnds() {
    const f = dirFrom;
    dirFrom = dirTo;
    dirTo = f;
    route = null;
    stepIndex = null;
    setData('route', routeData());
    if (dirFrom && dirTo) void getRoute();
  }

  function setProfile(p: Profile) {
    dirProfile = p;
    if (dirFrom && dirTo) void getRoute();
  }

  async function getRoute() {
    if (!dirFrom || !dirTo) return;
    routeAbort?.abort();
    const ctl = new AbortController();
    routeAbort = ctl;
    routing = true;
    routeError = null;
    stepIndex = null;
    try {
      route = await mapsApi.route(dirFrom, dirTo, dirProfile, ctl.signal);
      setData('route', routeData());
      fitRoute();
    } catch (e) {
      if (ctl.signal.aborted) return;
      route = null;
      routeError = e instanceof Error ? e.message : String(e);
      setData('route', routeData());
    } finally {
      if (routeAbort === ctl) routing = false;
    }
  }

  function fitRoute() {
    if (!map || !route || !route.line.length) return;
    let [w, s, e, n] = [Infinity, Infinity, -Infinity, -Infinity];
    for (const [lon, lat] of route.line) {
      w = Math.min(w, lon);
      e = Math.max(e, lon);
      s = Math.min(s, lat);
      n = Math.max(n, lat);
    }
    const narrow = (container?.clientWidth ?? 0) <= 600;
    const h = container?.clientHeight ?? 400;
    const padding = narrow
      ? { top: 30, left: 30, right: 30, bottom: Math.round(h * 0.55) + 20 }
      : { top: 40, bottom: 40, right: 60, left: 340 };
    map.fitBounds(
      [
        [w, s],
        [e, n],
      ],
      { padding, maxZoom: 16, duration: 400 },
    );
  }

  function showStep(i: number) {
    if (!route) return;
    const n = route.steps.length;
    stepIndex = Math.max(0, Math.min(n - 1, i));
    const st = route.steps[stepIndex];
    setData('route', routeData());
    map?.easeTo({ center: [st.lon, st.lat], zoom: Math.max(map.getZoom(), 15) });
  }

  function clearRoute() {
    routeAbort?.abort();
    route = null;
    dirFrom = null;
    dirTo = null;
    stepIndex = null;
    routeError = null;
    picking = null;
    setData('route', routeData());
  }

  function mapCenter() {
    const c = map?.getCenter();
    return c ? { lat: c.lat, lon: c.lng } : null;
  }

  function setMeasuring(on: boolean) {
    measuring = on;
    if (on) {
      picking = null;
      mode = null;
      draft = null;
      popup?.remove();
    } else {
      ruler = [];
      setData('ruler', rulerData());
    }
    if (map) map.getCanvas().style.cursor = on ? 'crosshair' : '';
  }

  function undoRuler() {
    ruler = ruler.slice(0, -1);
    setData('ruler', rulerData());
  }

  function clearRuler() {
    ruler = [];
    setData('ruler', rulerData());
  }

  function style() {
    return buildStyle({
      origin: location.origin,
      basePath: location.pathname,
      regions,
      theme,
      toggles,
      pins: pinsData(),
      here: hereData(),
      focus: focusData(),
      ruler: rulerData(),
      route: routeData(),
    });
  }

  function setData(id: string, data: FeatureCollection) {
    (map?.getSource(id) as GeoJSONSource | undefined)?.setData(data);
  }

  /**
   * Where the map opens: the topo regions, else the region add-ons, else the world
   * overview. Add-ons can sit on different continents; when their union is wider
   * than a third of the world, the map opens on the first one only.
   */
  function unionBounds(): [number, number, number, number] | null {
    const topo = regions.filter((r) => !r.overview && r.schema !== 'protomaps');
    const addons = regions.filter((r) => !r.overview && r.schema === 'protomaps');
    const pick = topo.length ? topo : addons.length ? addons : regions;
    const bs = pick.map((r) => r.bounds).filter((b): b is [number, number, number, number] => !!b);
    if (!bs.length) return null;
    const u = bs.reduce((a, b) => [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])]);
    return u[2] - u[0] > 120 && pick !== regions ? bs[0] : u;
  }

  onMount(() => {
    void init();
    observer = new MutationObserver(() => (theme = currentTheme()));
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
    media = window.matchMedia?.('(prefers-color-scheme: dark)') ?? null;
    media?.addEventListener('change', onMedia);
  });

  function onMedia() {
    theme = currentTheme();
  }

  onDestroy(() => {
    observer?.disconnect();
    media?.removeEventListener('change', onMedia);
    clearTimeout(searchTimer);
    clearTimeout(moveTimer);
    clearTimeout(pressTimer);
    popup?.remove();
    map?.remove();
    map = null;
  });

  async function init() {
    try {
      const [packs, pinFile] = await Promise.all([mapsApi.packs(), mapsApi.pins().catch(() => null)]);
      regions = packs.regions.filter((r) => r.layers.length > 0);
      if (pinFile) {
        pins = pinFile.pins;
        here = pinFile.here;
      }
    } catch (e) {
      loadError = e instanceof Error ? e.message : String(e);
    } finally {
      loaded = true;
    }
    if (!regions.length || !container) return;

    setWorkerUrl(workerUrl);
    if (!protocolAdded) {
      addProtocol('pmtiles', protocol.tile);
      protocolAdded = true;
    }
    samplers = [];
    for (const r of regions) {
      for (const l of r.layers) {
        const p = new PMTiles(`${location.origin}${l.url}`);
        protocol.add(p);
        if (l.kind === 'hillshade') {
          samplers.push({ bounds: l.bounds, sampler: new ElevationSampler(p, l.min_zoom, l.max_zoom, l.bounds) });
        }
      }
    }

    const bounds = unionBounds();
    const start = untrack(() => focus);
    if (start.lat !== null && start.lon !== null) {
      focusPoint = { lat: start.lat, lon: start.lon, name: start.label };
    }
    map = new MlMap({
      container,
      style: style(),
      attributionControl: false,
      maxZoom: 17,
      ...(start.lat !== null && start.lon !== null
        ? { center: [start.lon, start.lat] as [number, number], zoom: start.zoom ?? 13 }
        : here
          ? { center: [here.lon, here.lat] as [number, number], zoom: 12 }
          : bounds
            ? { bounds, fitBoundsOptions: { padding: 20 } }
            : { center: [0, 0] as [number, number], zoom: 2 }),
    });
    map.addControl(new NavigationControl({ showCompass: true, visualizePitch: false }), 'top-right');
    map.addControl(new ScaleControl({ unit: 'imperial' }), 'bottom-left');
    map.on('mousemove', onMove);
    map.on('click', onClick);
    map.on('contextmenu', (e) => {
      e.preventDefault();
      openMenu(e.lngLat.lng, e.lngLat.lat);
    });
    map.on('touchstart', onTouchStart);
    map.on('touchmove', onTouchMove);
    map.on('touchend', cancelPress);
    map.on('touchcancel', cancelPress);
    map.on('dragstart', cancelPress);
    map.on('moveend', () => {
      if (!readout && map) {
        const c = map.getCenter();
        void updateReadout(c.lng, c.lat);
      }
    });
    map.once('load', () => {
      if (!map) return;
      // The page's CSS loads with it, so the container can change size after creation.
      map.resize();
      if (start.lat === null && !here && bounds) map.fitBounds(bounds, { padding: 20, duration: 0 });
      const c = map.getCenter();
      void updateReadout(c.lng, c.lat);
      // Opened from a chat answer with a route.
      if (start.route) openRoute(start.route);
    });
  }

  function openRoute(r: NonNullable<MapFocus['route']>) {
    panel = 'directions';
    dirFrom = r.from;
    dirTo = r.to;
    dirProfile = r.profile;
    void getRoute();
  }

  // Theme changes rebuild the style (sources stay cached).
  $effect(() => {
    void theme;
    untrack(() => {
      if (map) map.setStyle(style());
    });
  });

  // Chat links with a route while the map is already open: open directions.
  $effect(() => {
    const r = focus.route;
    untrack(() => {
      if (map?.loaded() && r) openRoute(r);
    });
  });

  // Chat links and in-app links: fly to the place.
  $effect(() => {
    const f = focus;
    untrack(() => {
      if (!map || f.lat === null || f.lon === null) return;
      focusPoint = { lat: f.lat, lon: f.lon, name: f.label };
      setData('focus', focusData());
      map.flyTo({ center: [f.lon, f.lat], zoom: f.zoom ?? Math.max(map.getZoom(), 13) });
    });
  });

  function setToggle(id: ToggleId, on: boolean) {
    toggles = { ...toggles, [id]: on };
    try {
      localStorage.setItem(TOGGLES_KEY, JSON.stringify(toggles));
    } catch {
      // storage unavailable
    }
    if (!map) return;
    for (const layer of toggleLayerIds(regions, id)) {
      if (map.getLayer(layer)) map.setLayoutProperty(layer, 'visibility', on ? 'visible' : 'none');
    }
  }

  async function updateReadout(lon: number, lat: number) {
    const s = samplers.find(({ bounds: [w, so, e, n] }) => lon >= w && lon <= e && lat >= so && lat <= n);
    const zoom = map?.getZoom() ?? 13;
    const elevation = s ? await s.sampler.at(lon, lat, Math.max(zoom, 12)) : null;
    readout = { lat, lon, elevation };
  }

  function onMove(e: MapMouseEvent) {
    clearTimeout(moveTimer);
    const { lng, lat } = e.lngLat;
    moveTimer = setTimeout(() => void updateReadout(lng, lat), 60);
  }

  function el(tag: string, text?: string, cls?: string): HTMLElement {
    const n = document.createElement(tag);
    if (text !== undefined) n.textContent = text;
    if (cls) n.className = cls;
    return n;
  }

  const KIND_LABEL: Record<string, string> = {
    hospital: 'Hospital',
    shelter: 'Shelter site (listed; may not be open)',
    assembly_point: 'Assembly point',
    drinking_water: 'Drinking water (as mapped)',
    water_source: 'Water source (may not be drinkable)',
    water_point: 'Water source (may not be drinkable)',
    water_well: 'Well (may not be drinkable)',
    water_tank: 'Water tank (may not be drinkable)',
    spring: 'Spring (may not be drinkable)',
    pharmacy: 'Pharmacy',
    fuel: 'Fuel',
    police: 'Police',
    fire_station: 'Fire station',
  };

  function onTouchStart(e: MapTouchEvent) {
    cancelPress();
    if (e.points.length !== 1) return;
    pressStart = { x: e.point.x, y: e.point.y };
    const { lng, lat } = e.lngLat;
    pressTimer = setTimeout(() => {
      pressTimer = undefined;
      suppressClickUntil = Date.now() + 800;
      openMenu(lng, lat);
    }, 550);
  }

  function onTouchMove(e: MapTouchEvent) {
    if (pressStart && Math.hypot(e.point.x - pressStart.x, e.point.y - pressStart.y) > 10) cancelPress();
  }

  function cancelPress() {
    clearTimeout(pressTimer);
    pressTimer = undefined;
    pressStart = null;
  }

  function menuButton(label: string, action: () => void): HTMLButtonElement {
    const b = el('button', label, 'menuitem') as HTMLButtonElement;
    b.type = 'button';
    b.onclick = () => {
      popup?.remove();
      action();
    };
    return b;
  }

  /** Right click or long press: what to do with this point. */
  function openMenu(lng: number, lat: number) {
    if (!map || Date.now() - lastMenuAt < 600) return;
    lastMenuAt = Date.now();
    void updateReadout(lng, lat);
    const box = el('div', undefined, 'popup menu');
    box.setAttribute('role', 'menu');
    box.append(el('p', `${lat.toFixed(5)}, ${lng.toFixed(5)}`, 'coords'));
    box.append(
      menuButton('Ask about this spot', () => void askAboutSpot(lng, lat)),
      ...(hasRoads
        ? [
            menuButton('Directions from here', () => {
              openDirections();
              setEnd('from', { lat, lon: lng, label: `Point ${lat.toFixed(4)}, ${lng.toFixed(4)}` });
            }),
            menuButton('Directions to here', () => {
              openDirections();
              setEnd('to', { lat, lon: lng, label: `Point ${lat.toFixed(4)}, ${lng.toFixed(4)}` });
            }),
          ]
        : []),
      menuButton('Measure from here', () => {
        setMeasuring(true);
        ruler = [[lng, lat]];
        setData('ruler', rulerData());
      }),
      menuButton('Drop a pin here', () => {
        setMeasuring(false);
        draft = { lat, lon: lng, name: '', note: '' };
        panel = null;
      }),
      menuButton('I’m here', () => void placeHere(lat, lng)),
    );
    for (const b of box.querySelectorAll('button')) b.setAttribute('role', 'menuitem');
    popup?.remove();
    // Not closed by the map click that ends a long press; onClick closes it instead.
    popup = new Popup({ closeButton: true, closeOnClick: false, maxWidth: '240px' })
      .setLngLat([lng, lat])
      .setDOMContent(box)
      .addTo(map);
    box.querySelector('button')?.focus();
  }

  /** Resolves when the map has drawn the current view (or after 3 s). */
  function mapIdle(): Promise<void> {
    return new Promise((resolve) => {
      if (!map) return resolve();
      const t = setTimeout(resolve, 3000);
      map.once('idle', () => {
        clearTimeout(t);
        resolve();
      });
      map.triggerRepaint();
    });
  }

  async function elevationAt(lon: number, lat: number): Promise<number | null> {
    const s = samplers.find(({ bounds: [w, so, e, n] }) => lon >= w && lon <= e && lat >= so && lat <= n);
    return s ? s.sampler.at(lon, lat, 13) : null;
  }

  /** What the loaded tiles show at the point: flood zones, named areas, marked places. */
  function tileFacts(lng: number, lat: number): Pick<SpotFacts, 'flood' | 'areas' | 'marked'> {
    const flood: string[] = [];
    const areas: string[] = [];
    const marked: string[] = [];
    let floodChecked = false;
    if (!map) return { flood: null, areas, marked };
    for (const r of regions) {
      // The world overview has no flood zones, and its water layer includes the sea.
      if (r.overview || r.schema === 'protomaps') continue;
      const b = r.bounds;
      if (b && !(lng >= b[0] && lng <= b[2] && lat >= b[1] && lat <= b[3])) continue;
      const ov = `overlays-${r.id}`;
      if (map.getSource(ov)) {
        floodChecked = true;
        for (const f of map.querySourceFeatures(ov, { sourceLayer: 'flood_zones' })) {
          if (polygonContains(f.geometry, lng, lat)) {
            const z = f.properties?.zone;
            flood.push(floodLabel(String(f.properties?.kind ?? ''), z ? String(z) : undefined));
          }
        }
      }
      const base = `basemap-${r.id}`;
      if (map.getSource(base)) {
        for (const f of map.querySourceFeatures(base, { sourceLayer: 'landuse' })) {
          const name = f.properties?.name;
          if (name && polygonContains(f.geometry, lng, lat)) areas.push(`${name} (${kindLabel(String(f.properties?.kind ?? 'area'))})`);
        }
        for (const f of map.querySourceFeatures(base, { sourceLayer: 'water' })) {
          if (polygonContains(f.geometry, lng, lat)) {
            const name = f.properties?.name;
            areas.push(name ? `${name} (water)` : 'water (a lake, pond, or river)');
          }
        }
      }
    }
    const pt = map.project([lng, lat]);
    const layers = regions
      .flatMap((r) => ['hospitals', 'shelters', 'water-sources', 'pois'].map((l) => `${l}-${r.id}`))
      .filter((l) => map?.getLayer(l));
    if (layers.length) {
      for (const f of map.queryRenderedFeatures(
        [
          [pt.x - 10, pt.y - 10],
          [pt.x + 10, pt.y + 10],
        ],
        { layers },
      )) {
        const kind = kindLabel(String(f.properties?.kind ?? (f.layer.id.startsWith('shelters') ? 'shelter' : 'place')));
        const name = f.properties?.name;
        marked.push(name ? `${name} (${kind})` : kind);
      }
    }
    return { flood: floodChecked ? flood : null, areas, marked };
  }

  async function askAboutSpot(lng: number, lat: number) {
    if (!map) return;
    setMeasuring(false);
    mode = null;
    panel = 'spot';
    spotFacts = null;
    spotError = null;
    spotQuestion = DEFAULT_SPOT_QUESTION;
    spotLoading = true;
    focusPoint = { lat, lon: lng, name: 'This spot' };
    setData('focus', focusData());
    try {
      // Overlays and labels have full detail from zoom 12.
      if (map.getZoom() < 12) map.jumpTo({ center: [lng, lat], zoom: 13 });
      await mapIdle();
      const [spot, elevationM] = await Promise.all([
        mapsApi.spot(lat, lng).catch((e) => {
          spotError = e instanceof Error ? e.message : String(e);
          return null;
        }),
        elevationAt(lng, lat).catch(() => null),
      ]);
      spotFacts = { lat, lon: lng, elevationM, ...tileFacts(lng, lat), spot };
    } finally {
      spotLoading = false;
    }
  }

  async function askInChat() {
    if (!spotFacts || asking) return;
    asking = true;
    spotError = null;
    try {
      const chat = await api.createChat();
      pending.text = spotMessage(spotFacts, spotQuestion);
      await app.refreshChats();
      navigate(`#/chat/${encodeURIComponent(chat.id)}`);
    } catch (e) {
      spotError = e instanceof Error ? e.message : String(e);
    } finally {
      asking = false;
    }
  }

  function onClick(e: MapMouseEvent) {
    if (!map) return;
    if (Date.now() < suppressClickUntil) return;
    popup?.remove();
    const { lng, lat } = e.lngLat;
    void updateReadout(lng, lat);
    if (picking) {
      setEnd(picking, { lat, lon: lng, label: `Point ${lat.toFixed(4)}, ${lng.toFixed(4)}` });
      return;
    }
    if (measuring) {
      ruler = [...ruler, [lng, lat]];
      setData('ruler', rulerData());
      return;
    }
    if (mode === 'pin') {
      mode = null;
      draft = { lat, lon: lng, name: '', note: '' };
      panel = null;
      return;
    }
    if (mode === 'here') {
      mode = null;
      void placeHere(lat, lng);
      return;
    }
    const layers = ['pins', ...regions.flatMap((r) => ['hospitals', 'shelters', 'water-sources', 'pois'].map((l) => `${l}-${r.id}`))].filter(
      (l) => map?.getLayer(l),
    );
    const hit = map.queryRenderedFeatures(e.point, { layers })[0];
    if (!hit) return;
    const props = (hit.properties ?? {}) as Record<string, string>;
    const box = el('div', undefined, 'popup');
    if (hit.layer.id === 'pins') {
      const pin = pins.find((p) => p.id === props.id);
      if (!pin) return;
      box.append(el('strong', pin.name));
      if (pin.note) box.append(el('p', pin.note));
      box.append(el('p', `${pin.lat.toFixed(5)}, ${pin.lon.toFixed(5)}`, 'coords'));
      const del = el('button', 'Delete pin', 'btn small danger') as HTMLButtonElement;
      del.type = 'button';
      del.onclick = () => void removePin(pin.id);
      box.append(del);
    } else {
      box.append(el('strong', props.name || KIND_LABEL[props.kind] || 'Place'));
      if (props.name && KIND_LABEL[props.kind]) box.append(el('p', KIND_LABEL[props.kind]));
      if (props.source) box.append(el('p', `Source: ${props.source}`, 'coords'));
    }
    popup?.remove();
    popup = new Popup({ closeButton: true, maxWidth: '260px' }).setLngLat(e.lngLat).setDOMContent(box).addTo(map);
  }

  async function savePin() {
    if (!draft) return;
    actionError = null;
    try {
      const pin = await mapsApi.addPin({ name: draft.name.trim() || 'Pin', note: draft.note, lat: draft.lat, lon: draft.lon });
      pins = [...pins, pin];
      setData('pins', pinsData());
      draft = null;
    } catch (e) {
      actionError = e instanceof Error ? e.message : String(e);
    }
  }

  async function removePin(id: string) {
    actionError = null;
    try {
      await mapsApi.deletePin(id);
      pins = pins.filter((p) => p.id !== id);
      setData('pins', pinsData());
      popup?.remove();
    } catch (e) {
      actionError = e instanceof Error ? e.message : String(e);
    }
  }

  async function placeHere(lat: number, lon: number) {
    actionError = null;
    try {
      here = await mapsApi.setHere(lat, lon);
      setData('here', hereData());
    } catch (e) {
      actionError = e instanceof Error ? e.message : String(e);
    }
  }

  async function clearHere() {
    actionError = null;
    try {
      await mapsApi.clearHere();
      here = null;
      setData('here', hereData());
    } catch (e) {
      actionError = e instanceof Error ? e.message : String(e);
    }
  }

  function onSearchInput() {
    clearTimeout(searchTimer);
    const q = query.trim();
    if (!q) {
      results = [];
      return;
    }
    searchTimer = setTimeout(() => void runSearch(q), 200);
  }

  async function runSearch(q: string) {
    searchAbort?.abort();
    const ctl = new AbortController();
    searchAbort = ctl;
    searching = true;
    try {
      const c = map?.getCenter();
      results = await mapsApi.places(q, c ? { lat: c.lat, lon: c.lng } : undefined, 8, ctl.signal);
    } catch {
      if (!ctl.signal.aborted) results = [];
    } finally {
      if (searchAbort === ctl) searching = false;
    }
  }

  function zoomFor(kind: string): number {
    return kind === 'city' ? 11 : kind === 'town' || kind === 'water' ? 12 : kind === 'village' || kind === 'peak' ? 13 : 14;
  }

  function pick(p: Place) {
    results = [];
    query = p.name;
    focusPoint = { lat: p.lat, lon: p.lon, name: p.name };
    setData('focus', focusData());
    // The world map has towns and main roads only: no use zooming in further.
    map?.flyTo({ center: [p.lon, p.lat], zoom: p.overview ? Math.min(zoomFor(p.kind), 11) : zoomFor(p.kind) });
  }

  function flyTo(lat: number, lon: number) {
    map?.flyTo({ center: [lon, lat], zoom: Math.max(map.getZoom(), 14) });
  }

  function kindText(kind: string): string {
    return KIND_LABEL[kind] ?? kind.replace(/_/g, ' ');
  }

  // Credits come from each region pack's region-<id>.json (map-build writes them).
  const attribution = $derived([...new Set(regions.flatMap((r) => r.attribution))].join(' · '));
  const totalMb = $derived(regions.reduce((s, r) => s + r.size_bytes, 0) / 1e6);
</script>

<div class="mappage">
  {#if !loaded}
    <p class="note" role="status">Loading the map…</p>
  {:else if loadError}
    <div class="note"><p class="error-box" role="alert">The map could not be loaded: {loadError}</p></div>
  {:else if !regions.length}
    <div class="note">
      <h1>No maps on this stick</h1>
      <p>This stick has no offline map packs. Map packs go in the <code>maps</code> folder on the stick.</p>
    </div>
  {/if}

  {#if regions.length}
    <div class="toolbar">
      <form class="search" role="search" onsubmit={(e) => { e.preventDefault(); if (results[0]) pick(results[0]); }}>
        <input
          type="search"
          placeholder="Find a place, for example a town or hospital"
          aria-label="Find a place on the map"
          bind:value={query}
          oninput={onSearchInput}
          autocomplete="off"
        />
        {#if results.length}
          <ul class="results" role="listbox" aria-label="Places">
            {#each results as r, i (i)}
              <li role="option" aria-selected="false">
                <button type="button" onclick={() => pick(r)}>
                  <span class="rname">{r.name}</span>
                  <span class="rkind">{kindText(r.kind)}{r.area ? ` · ${r.area}` : ''}{r.overview ? ' · world map' : ''}{r.distance_km !== undefined ? ` · ${(r.distance_km * 0.621371).toFixed(1)} mi` : ''}</span>
                </button>
              </li>
            {/each}
          </ul>
        {:else if searching}
          <p class="results empty">Searching…</p>
        {/if}
      </form>
      <div class="actions">
        <button type="button" class="btn small" aria-pressed={panel === 'layers'} onclick={() => (panel = panel === 'layers' ? null : 'layers')}>Layers</button>
        {#if hasRoads}
          <button type="button" class="btn small" aria-pressed={panel === 'directions'} onclick={() => (panel === 'directions' ? (panel = null) : openDirections())}>Directions</button>
        {/if}
        <button type="button" class="btn small" aria-pressed={measuring} onclick={() => setMeasuring(!measuring)}>Measure</button>
        <button type="button" class="btn small" aria-pressed={mode === 'pin'} onclick={() => { setMeasuring(false); mode = mode === 'pin' ? null : 'pin'; draft = null; }}>Drop pin</button>
        <button type="button" class="btn small" aria-pressed={mode === 'here'} onclick={() => { setMeasuring(false); mode = mode === 'here' ? null : 'here'; }}>I’m here</button>
        <button type="button" class="btn small" aria-pressed={panel === 'pins'} onclick={() => (panel = panel === 'pins' ? null : 'pins')}>Pins ({pins.length})</button>
      </div>
    </div>
  {/if}

  <div class="mapwrap" class:hidden={!regions.length}>
    <div class="map" bind:this={container} aria-label="Offline map" role="region"></div>

    {#if mode}
      <div class="hint" role="status">
        {mode === 'pin' ? 'Tap the map where the pin should go.' : 'Tap the map where you are. The app has no GPS, so place it yourself.'}
        <button type="button" class="btn small" onclick={() => (mode = null)}>Cancel</button>
      </div>
    {/if}

    {#if picking}
      <div class="hint" role="status">
        Tap the map for the {picking === 'from' ? 'start' : 'destination'}.
        <button type="button" class="btn small" onclick={() => (picking = null)}>Cancel</button>
      </div>
    {/if}

    {#if measuring}
      <div class="hint measure" role="status" aria-live="polite">
        <span class="measure-text">
          {#if ruler.length < 2}
            Tap the map to add points.
          {:else}
            <strong>{formatDistance(rulerTotal)}</strong>
          {/if}
          <span class="small">Straight line, not by road.</span>
        </span>
        <button type="button" class="btn small" disabled={!ruler.length} onclick={undoRuler}>Undo</button>
        <button type="button" class="btn small" disabled={!ruler.length} onclick={clearRuler}>Clear</button>
        <button type="button" class="btn small" onclick={() => setMeasuring(false)}>Done</button>
      </div>
    {/if}

    {#if focusPoint && !mode && !measuring && !picking && panel !== 'directions' && !draft && !actionError}
      <div class="hint" role="status">
        {focusPoint.name || 'This place'}
        <button
          type="button"
          class="btn small"
          onclick={() => focusPoint && (draft = { lat: focusPoint.lat, lon: focusPoint.lon, name: focusPoint.name, note: '' })}
        >Save as pin</button>
        <button type="button" class="btn small" aria-label="Close" onclick={() => { focusPoint = null; setData('focus', focusData()); }}>Close</button>
      </div>
    {/if}

    {#if actionError}
      <div class="hint error-box" role="alert">
        {actionError}
        <button type="button" class="btn small" onclick={() => (actionError = null)}>Dismiss</button>
      </div>
    {/if}

    {#if panel === 'layers'}
      <aside class="panel" aria-label="Map layers">
        <h2>Layers</h2>
        {#each TOGGLES as t (t.id)}
          <label class="toggle">
            <input type="checkbox" checked={toggles[t.id]} onchange={(e) => setToggle(t.id, (e.currentTarget as HTMLInputElement).checked)} />
            {t.label}
          </label>
        {/each}
        <p class="small">
          {#each regions as r (r.id)}{r.name}{r.built ? `, built ${r.built}` : ''}. {/each}
          {totalMb.toFixed(0)} MB on the stick. Flood zones and shelter sites can be out of date.
        </p>
      </aside>
    {:else if panel === 'directions'}
      <aside class="panel directions" aria-label="Directions">
        <div class="phead">
          <h2>Directions</h2>
          <button type="button" class="btn small" aria-label="Close directions" onclick={() => { picking = null; panel = null; }}>Close</button>
        </div>
        <p class="notice" role="note">{ROUTE_NOTICE}</p>
        <PlaceField label="From" value={dirFrom} {here} picking={picking === 'from'} center={mapCenter} onchange={(e) => setEnd('from', e)} onpickmap={() => (picking = picking === 'from' ? null : 'from')} />
        <PlaceField label="To" value={dirTo} {here} picking={picking === 'to'} center={mapCenter} onchange={(e) => setEnd('to', e)} onpickmap={() => (picking = picking === 'to' ? null : 'to')} />
        <div class="dirrow" role="radiogroup" aria-label="Travel by">
          <button type="button" class="btn small" role="radio" aria-checked={dirProfile === 'car'} onclick={() => setProfile('car')}>Car</button>
          <button type="button" class="btn small" role="radio" aria-checked={dirProfile === 'foot'} onclick={() => setProfile('foot')}>Walk</button>
          <span class="grow"></span>
          <button type="button" class="btn small" disabled={!dirFrom && !dirTo} onclick={swapEnds}>Swap</button>
          <button type="button" class="btn small" disabled={!dirFrom && !dirTo} onclick={clearRoute}>Clear</button>
        </div>
        {#if routing}
          <p class="small" role="status">Finding a route…</p>
        {:else if routeError}
          <p class="error-box" role="alert">{routeError}</p>
        {:else if route}
          <p class="summary" role="status"><strong>{routeSummary(route)}</strong></p>
          {#each offRoadNotes(route) as n, i (i)}
            <p class="small">{n}</p>
          {/each}
          <div class="dirrow">
            <button type="button" class="btn small" disabled={stepIndex === 0} onclick={() => showStep(stepIndex === null ? 0 : stepIndex - 1)}>Previous step</button>
            <button type="button" class="btn small" disabled={stepIndex === route.steps.length - 1} onclick={() => showStep(stepIndex === null ? 0 : stepIndex + 1)}>Next step</button>
          </div>
          <ol class="steps">
            {#each route.steps as st, i (i)}
              <li class:current={stepIndex === i}>
                <button type="button" class="step" aria-current={stepIndex === i ? 'step' : undefined} onclick={() => showStep(i)}>
                  <span>{st.instruction}</span>
                  {#if stepDistance(st)}<span class="sd">{stepDistance(st)}</span>{/if}
                </button>
              </li>
            {/each}
          </ol>
        {:else if !dirFrom || !dirTo}
          <p class="small">Pick a start and a destination. The app has no GPS: use “I’m here” or tap the map.</p>
        {/if}
      </aside>
    {:else if panel === 'spot'}
      <aside class="panel spot" aria-label="Ask about this spot">
        <h2>Ask about this spot</h2>
        {#if spotLoading}
          <p class="small" role="status">Reading the map…</p>
        {:else if spotFacts}
          <ul class="facts">
            {#each spotFactLines(spotFacts) as line, i (i)}
              <li>{line}</li>
            {/each}
          </ul>
          <form onsubmit={(e) => { e.preventDefault(); void askInChat(); }}>
            <label class="q">Your question <textarea bind:value={spotQuestion} rows="2" maxlength="500"></textarea></label>
            <p class="small">The answer uses only these map facts and the library. Answers can be wrong.</p>
            <div class="row">
              <button type="button" class="btn small" onclick={() => (panel = null)}>Cancel</button>
              <button type="submit" class="btn small primary" disabled={asking}>Ask in a new chat</button>
            </div>
          </form>
        {/if}
        {#if spotError}
          <p class="error-box" role="alert">{spotError}</p>
        {/if}
      </aside>
    {:else if panel === 'pins'}
      <aside class="panel" aria-label="My pins">
        <h2>My pins</h2>
        {#if here}
          <div class="pinrow">
            <button type="button" class="link" onclick={() => here && flyTo(here.lat, here.lon)}>I’m here</button>
            <button type="button" class="btn small" onclick={clearHere}>Clear</button>
          </div>
        {/if}
        {#if !pins.length}
          <p class="small">No pins yet. Use “Drop pin”, then tap the map.</p>
        {:else}
          <ul class="pinlist">
            {#each pins as p (p.id)}
              <li class="pinrow">
                <button type="button" class="link" onclick={() => flyTo(p.lat, p.lon)}>{p.name}</button>
                <button type="button" class="btn small" aria-label={`Delete ${p.name}`} onclick={() => removePin(p.id)}>Delete</button>
              </li>
            {/each}
          </ul>
        {/if}
      </aside>
    {/if}

    {#if draft}
      <form class="panel draft" aria-label="New pin" onsubmit={(e) => { e.preventDefault(); void savePin(); }}>
        <h2>New pin</h2>
        <p class="small">{draft.lat.toFixed(5)}, {draft.lon.toFixed(5)}</p>
        <label>Name <input type="text" bind:value={draft.name} maxlength="200" placeholder="Pin" /></label>
        <label>Note <textarea bind:value={draft.note} maxlength="2000" rows="2"></textarea></label>
        <div class="row">
          <button type="button" class="btn small" onclick={() => (draft = null)}>Cancel</button>
          <button type="submit" class="btn small primary">Save pin</button>
        </div>
      </form>
    {/if}

    <div class="readout" aria-live="off">
      {#if readout}
        <span>{readout.elevation !== null ? formatElevation(readout.elevation) : 'No elevation here'}</span>
        <span class="coords">{readout.lat.toFixed(5)}, {readout.lon.toFixed(5)}</span>
      {/if}
    </div>
    <div class="attrib">{attribution}</div>
  </div>
</div>

<style>
  .mappage {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .note {
    padding: 1.5rem;
    max-width: 640px;
  }
  .toolbar {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
    padding: 0.5rem 0.75rem;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }
  .search {
    position: relative;
    flex: 1 1 260px;
    min-width: 0;
  }
  .search input {
    width: 100%;
  }
  .results {
    position: absolute;
    z-index: 20;
    left: 0;
    right: 0;
    top: calc(100% + 4px);
    margin: 0;
    padding: 0.25rem;
    list-style: none;
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    box-shadow: var(--shadow);
    max-height: 50vh;
    overflow-y: auto;
  }
  .results.empty {
    padding: 0.5rem 0.75rem;
    color: var(--text-muted);
  }
  .results button {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    border: 0;
    background: none;
    color: var(--text);
    padding: 0.45rem 0.6rem;
    border-radius: var(--radius);
    text-align: left;
  }
  .results button:hover,
  .results button:focus-visible {
    background: var(--surface-2);
  }
  .rkind {
    font-family: var(--mono);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    font-size: 11px;
    color: var(--muted);
  }
  .actions {
    display: flex;
    gap: 0.35rem;
    flex-wrap: wrap;
  }
  .actions [aria-pressed='true'] {
    background: var(--raised);
    border-color: var(--accent);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .mapwrap {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .mapwrap.hidden {
    display: none;
  }
  .map {
    position: absolute;
    inset: 0;
  }
  .hint {
    position: absolute;
    top: 0.6rem;
    left: 50%;
    transform: translateX(-50%);
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 0.6rem;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.45rem 0.7rem;
    box-shadow: var(--shadow);
    max-width: calc(100% - 1.5rem);
  }
  .measure-text {
    display: flex;
    flex-direction: column;
    line-height: 1.25;
  }
  .measure-text .small {
    font-size: 0.75rem;
  }
  .panel {
    position: absolute;
    z-index: 6;
    top: 0.6rem;
    left: 0.6rem;
    width: min(300px, calc(100% - 1.2rem));
    max-height: calc(100% - 4rem);
    overflow-y: auto;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.75rem 0.9rem;
    box-shadow: var(--shadow);
  }
  .panel h2 {
    font-family: var(--mono);
    font-size: 12px;
    font-weight: 500;
    letter-spacing: 0.14em;
    color: var(--muted);
    margin: 0 0 0.6rem;
  }
  .toggle {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    padding: 0.25rem 0;
  }
  .small {
    font-size: 0.85rem;
    color: var(--text-muted);
  }
  .pinlist {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .pinrow {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem;
    padding: 0.25rem 0;
  }
  .link {
    border: 0;
    background: none;
    color: var(--link);
    text-decoration: underline;
    padding: 0;
    text-align: left;
  }
  .phead {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem;
  }
  .notice {
    margin: 0 0 0.6rem;
    padding: 0.45rem 0.6rem;
    border-radius: var(--radius);
    border: 1px solid var(--border);
    background: var(--surface-2);
    font-size: 0.85rem;
  }
  .dirrow {
    display: flex;
    gap: 0.35rem;
    flex-wrap: wrap;
    align-items: center;
    margin-bottom: 0.5rem;
  }
  .dirrow .grow {
    flex: 1;
  }
  .dirrow [aria-checked='true'] {
    background: var(--raised);
    border-color: var(--accent);
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .summary {
    margin: 0.2rem 0 0.4rem;
  }
  .steps {
    margin: 0;
    padding-left: 1.4rem;
  }
  .steps li {
    margin: 0.1rem 0;
  }
  .step {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    width: 100%;
    border: 0;
    background: none;
    color: var(--text);
    text-align: left;
    padding: 0.3rem 0.4rem;
    border-radius: var(--radius);
    font: inherit;
  }
  .step:hover,
  .step:focus-visible,
  .steps li.current .step {
    background: var(--raised);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .sd {
    font-family: var(--mono);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    font-size: 11px;
    color: var(--muted);
  }
  .facts {
    margin: 0 0 0.6rem;
    padding-left: 1.1rem;
    font-size: 0.88rem;
  }
  .facts li {
    margin: 0.15rem 0;
  }
  .q {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    margin-bottom: 0.4rem;
  }
  .mapwrap :global(.popup.menu) {
    display: flex;
    flex-direction: column;
    gap: 0.15rem;
    min-width: 170px;
  }
  .mapwrap :global(.popup.menu .menuitem) {
    border: 0;
    background: none;
    color: var(--text);
    text-align: left;
    padding: 0.45rem 0.5rem;
    border-radius: var(--radius);
    font: inherit;
  }
  .mapwrap :global(.popup.menu .menuitem:hover),
  .mapwrap :global(.popup.menu .menuitem:focus-visible) {
    background: var(--surface-2);
  }
  .draft label {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
    margin-bottom: 0.5rem;
  }
  .row {
    display: flex;
    justify-content: flex-end;
    gap: 0.4rem;
  }
  .readout {
    position: absolute;
    z-index: 4;
    left: 50%;
    /* Clear of the attribution line. */
    bottom: 2rem;
    transform: translateX(-50%);
    display: flex;
    gap: 0.75rem;
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.25rem 0.75rem;
    font-family: var(--mono);
    font-size: 12px;
    letter-spacing: 0.06em;
    white-space: nowrap;
    pointer-events: none;
  }
  .readout:empty {
    display: none;
  }
  .coords {
    font-family: var(--mono);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .attrib {
    position: absolute;
    z-index: 4;
    right: 0;
    bottom: 0;
    background: color-mix(in srgb, var(--surface) 85%, transparent);
    color: var(--text);
    font-size: 0.75rem;
    padding: 0.1rem 0.45rem;
    border-top-left-radius: 0;
  }
  .mapwrap :global(.maplibregl-ctrl-group) {
    border-radius: var(--radius);
    box-shadow: 0 0 0 1px var(--line-strong);
  }
  .mapwrap :global(.maplibregl-ctrl-group button) {
    border-radius: 0;
  }
  .mapwrap :global(.maplibregl-ctrl-scale) {
    margin-bottom: 1.6rem;
  }
  .mapwrap :global(.maplibregl-popup-content) {
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    box-shadow: none;
    font: inherit;
  }
  .mapwrap :global(.maplibregl-popup-content .popup p) {
    margin: 0.25rem 0;
  }
  .mapwrap :global(.maplibregl-popup-close-button) {
    color: var(--text);
  }
  @media (max-width: 600px) {
    .mapwrap :global(.maplibregl-ctrl-scale) {
      margin-bottom: 3.4rem;
    }
    .readout {
      bottom: 1.6rem;
      font-size: 0.8rem;
    }
    .panel {
      top: auto;
      bottom: 3.2rem;
      left: 0.5rem;
      right: 0.5rem;
      width: auto;
      max-height: 55%;
    }
  }
</style>
