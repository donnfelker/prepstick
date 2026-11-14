import { describe, expect, it } from 'vitest';
import { bearingDeg, compass, distanceM, formatDistance, formatDuration, pathLengthM, type LonLat } from './measure';

describe('map ruler', () => {
  it('measures straight-line distance', () => {
    // Asheville to Black Mountain, about 21 km.
    const d = distanceM([-82.5515, 35.5951], [-82.3212, 35.6179]);
    expect(Math.abs(d - 21_000)).toBeLessThan(1_500);
    expect(distanceM([-82.5, 35.6], [-82.5, 35.6])).toBe(0);
  });

  it('adds up a path', () => {
    const pts: LonLat[] = [
      [-82.55, 35.6],
      [-82.54, 35.6],
      [-82.54, 35.61],
    ];
    const total = pathLengthM(pts);
    expect(total).toBeCloseTo(distanceM(pts[0], pts[1]) + distanceM(pts[1], pts[2]), 6);
    expect(pathLengthM([])).toBe(0);
    expect(pathLengthM([pts[0]])).toBe(0);
  });

  it('formats miles and kilometres', () => {
    expect(formatDistance(2000)).toBe('1.24 mi (2.00 km)');
    expect(formatDistance(50)).toBe('160 ft (50 m)');
    expect(formatDistance(30_000)).toBe('18.6 mi (30.0 km)');
    expect(formatDuration(30)).toBe('about 1 min');
    expect(formatDuration(3900)).toBe('about 1 h 5 min');
  });

  it('names compass directions', () => {
    expect(compass(bearingDeg([-82.55, 35.6], [-82.55, 35.7]))).toBe('north');
    expect(compass(bearingDeg([-82.55, 35.6], [-82.45, 35.6]))).toBe('east');
    expect(compass(bearingDeg([-82.55, 35.6], [-82.65, 35.5]))).toBe('southwest');
    expect(compass(-10)).toBe('north');
  });
});
