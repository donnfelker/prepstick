// Elevation under the cursor, read straight from the Terrain-RGB PMTiles.

/** Mapbox Terrain-RGB: height in metres. */
export function decodeTerrainRgb(r: number, g: number, b: number): number {
  return -10000 + (r * 65536 + g * 256 + b) * 0.1;
}

/** Tile and pixel for a point at zoom z (256 px tiles). */
export function tilePixel(lon: number, lat: number, z: number, size = 256) {
  const n = 2 ** z;
  const xf = ((lon + 180) / 360) * n;
  const rad = (lat * Math.PI) / 180;
  const yf = ((1 - Math.log(Math.tan(rad) + 1 / Math.cos(rad)) / Math.PI) / 2) * n;
  const x = Math.min(n - 1, Math.max(0, Math.floor(xf)));
  const y = Math.min(n - 1, Math.max(0, Math.floor(yf)));
  const px = Math.min(size - 1, Math.max(0, Math.floor((xf - x) * size)));
  const py = Math.min(size - 1, Math.max(0, Math.floor((yf - y) * size)));
  return { x, y, px, py };
}

export function formatElevation(m: number): string {
  const ft = Math.round(m * 3.28084);
  return `${ft.toLocaleString('en-US')} ft (${Math.round(m).toLocaleString('en-US')} m)`;
}

export interface TileSource {
  getZxy(z: number, x: number, y: number): Promise<{ data: ArrayBuffer } | undefined>;
}

/** Decodes and caches a few Terrain-RGB tiles. */
export class ElevationSampler {
  private cache = new Map<string, Promise<ImageData | null>>();

  constructor(
    private source: TileSource,
    private minZoom: number,
    private maxZoom: number,
    private bounds: [number, number, number, number],
    private maxCached = 32,
  ) {}

  /** Height in metres at a point, or null outside the data. */
  async at(lon: number, lat: number, mapZoom: number): Promise<number | null> {
    const [w, s, e, n] = this.bounds;
    if (lon < w || lon > e || lat < s || lat > n) return null;
    const z = Math.max(this.minZoom, Math.min(this.maxZoom, Math.round(mapZoom)));
    const { x, y, px, py } = tilePixel(lon, lat, z);
    const img = await this.tile(z, x, y);
    if (!img) return null;
    const i = (py * img.width + px) * 4;
    return decodeTerrainRgb(img.data[i], img.data[i + 1], img.data[i + 2]);
  }

  private tile(z: number, x: number, y: number): Promise<ImageData | null> {
    const key = `${z}/${x}/${y}`;
    let p = this.cache.get(key);
    if (!p) {
      p = this.load(z, x, y);
      this.cache.set(key, p);
      if (this.cache.size > this.maxCached) {
        const first = this.cache.keys().next().value;
        if (first !== undefined) this.cache.delete(first);
      }
    }
    return p;
  }

  private async load(z: number, x: number, y: number): Promise<ImageData | null> {
    try {
      const t = await this.source.getZxy(z, x, y);
      if (!t) return null;
      const bmp = await createImageBitmap(new Blob([t.data], { type: 'image/png' }), {
        premultiplyAlpha: 'none',
        colorSpaceConversion: 'none',
      });
      const canvas = new OffscreenCanvas(bmp.width, bmp.height);
      const ctx = canvas.getContext('2d', { willReadFrequently: true });
      if (!ctx) return null;
      ctx.drawImage(bmp, 0, 0);
      return ctx.getImageData(0, 0, bmp.width, bmp.height);
    } catch {
      return null;
    }
  }
}
