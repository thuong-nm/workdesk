import { describe, expect, it } from 'vitest';
import {
  conditionSlug,
  DEFICIENCIES,
  ENCODE_STEPS,
  LINEAR_TO_SRGB,
  MACHADO,
  matrixFor,
  SEVERITIES,
  simulate,
  simulatedName,
  SRGB_TO_LINEAR,
  toSrgb,
  type Deficiency,
  type Matrix3,
} from './logic';

const IDENTITY = [
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
];

/** One pixel through the simulation. */
const pixel = (rgb: [number, number, number], deficiency: Deficiency, severity: number) =>
  [...simulate({ data: Uint8ClampedArray.from([...rgb, 200]), width: 1, height: 1, deficiency, severity })];

const close = (a: Matrix3, b: readonly (readonly number[])[]) => a.every((row, r) => row.every((v, c) => Math.abs(v - b[r][c]) < 1e-9));

describe('the Machado table', () => {
  it('has eleven 3 × 3 matrices per deficiency, the first the identity', () => {
    for (const table of Object.values(MACHADO)) {
      expect(table).toHaveLength(11);
      for (const m of table) expect(m.map((row) => row.length)).toEqual([3, 3, 3]);
      expect(table[0]).toEqual(IDENTITY);
    }
  });

  it('holds the paper’s values', () => {
    expect(MACHADO.protan[10]).toEqual([
      [0.152286, 1.052583, -0.204868],
      [0.114503, 0.786281, 0.099216],
      [-0.003882, -0.048116, 1.051998],
    ]);
    expect(MACHADO.deutan[10]).toEqual([
      [0.367322, 0.860646, -0.227968],
      [0.280085, 0.672501, 0.047413],
      [-0.01182, 0.04294, 0.968881],
    ]);
    expect(MACHADO.tritan[10]).toEqual([
      [1.255528, -0.076749, -0.178779],
      [-0.078411, 0.930809, 0.147602],
      [0.004733, 0.691367, 0.3039],
    ]);
    expect(MACHADO.protan[5][0]).toEqual([0.458064, 0.679578, -0.137642]);
    expect(MACHADO.deutan[3][1]).toEqual([0.125303, 0.847755, 0.026942]);
    expect(MACHADO.tritan[7][2]).toEqual([-0.002346, 0.403492, 0.598854]);
  });

  it('has rows that sum to 1, so greys stay grey', () => {
    for (const table of Object.values(MACHADO)) {
      for (const m of table) for (const row of m) expect(Math.abs(row[0] + row[1] + row[2] - 1)).toBeLessThan(2e-6);
    }
  });
});

describe('matrixFor', () => {
  it('is the identity at severity 0, and the paper’s matrix at each step', () => {
    for (const d of DEFICIENCIES) expect(close(matrixFor(d, 0), IDENTITY)).toBe(true);
    expect(close(matrixFor('protan', 1), MACHADO.protan[10])).toBe(true);
    expect(close(matrixFor('deutan', 0.6), MACHADO.deutan[6])).toBe(true);
    expect(close(matrixFor('tritan', 0.3), MACHADO.tritan[3])).toBe(true);
  });

  it('interpolates between the two nearest steps, and clamps outside 0–1', () => {
    const half = MACHADO.deutan[6].map((row, r) => row.map((v, c) => (v + MACHADO.deutan[7][r][c]) / 2));
    expect(close(matrixFor('deutan', 0.65), half)).toBe(true);
    const quarter = MACHADO.protan[0].map((row, r) => row.map((v, c) => v + (MACHADO.protan[1][r][c] - v) * 0.25));
    expect(close(matrixFor('protan', 0.025), quarter)).toBe(true);
    expect(close(matrixFor('tritan', 1.5), MACHADO.tritan[10])).toBe(true);
    expect(close(matrixFor('tritan', -1), IDENTITY)).toBe(true);
  });

  it('turns colour into its luminance for achromatopsia, part way for a milder form', () => {
    const y = [0.2126, 0.7152, 0.0722];
    expect(close(matrixFor('achroma', 1), [y, y, y])).toBe(true);
    expect(close(matrixFor('achroma', 0.5), [y, y, y].map((row, r) => row.map((v, c) => (v + IDENTITY[r][c]) / 2)))).toBe(true);
  });
});

describe('the sRGB tables', () => {
  it('decode by IEC 61966-2-1', () => {
    expect(SRGB_TO_LINEAR[0]).toBe(0);
    expect(SRGB_TO_LINEAR[255]).toBe(1);
    expect(SRGB_TO_LINEAR[10]).toBeCloseTo(10 / 255 / 12.92, 12);
    expect(SRGB_TO_LINEAR[128]).toBeCloseTo(0.21586, 5);
  });

  it('encode every byte back to itself', () => {
    expect(LINEAR_TO_SRGB).toHaveLength(ENCODE_STEPS);
    for (let v = 0; v < 256; v++) expect(toSrgb(SRGB_TO_LINEAR[v])).toBe(v);
  });

  it('clamp what the matrices push out of range', () => {
    expect([toSrgb(-0.2), toSrgb(Number.NaN), toSrgb(1.3)]).toEqual([0, 0, 255]);
  });
});

describe('simulate', () => {
  it('keeps white white and black black, at every type and severity, and keeps alpha', () => {
    for (const d of DEFICIENCIES) {
      for (const s of [0, ...SEVERITIES, 65]) {
        expect(pixel([255, 255, 255], d, s), `${d} ${s}`).toEqual([255, 255, 255, 200]);
        expect(pixel([0, 0, 0], d, s), `${d} ${s}`).toEqual([0, 0, 0, 200]);
      }
    }
  });

  it('changes nothing at severity 0', () => {
    for (const d of DEFICIENCIES) expect(pixel([200, 30, 90], d, 0)).toEqual([200, 30, 90, 200]);
  });

  it('turns pure red into a dark olive under protanopia, as the paper’s matrix says', () => {
    // Linear (1, 0, 0) → (0.152286, 0.114503, −0.003882) → sRGB ≈ (108.8, 95.0, 0).
    expect(pixel([255, 0, 0], 'protan', 100)).toEqual([109, 95, 0, 200]);
    // Deuteranopia: (0.367322, 0.280085, −0.011820) → sRGB ≈ (163.2, 144.3, 0).
    expect(pixel([255, 0, 0], 'deutan', 100)).toEqual([163, 144, 0, 200]);
  });

  it('makes red and green alike under deuteranopia, but not under tritanopia', () => {
    const distance = (a: number[], b: number[]) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    const red: [number, number, number] = [220, 50, 40];
    const green: [number, number, number] = [90, 140, 40];
    expect(distance(pixel(red, 'deutan', 100), pixel(green, 'deutan', 100))).toBeLessThan(distance([...red], [...green]) / 3);
    expect(distance(pixel(red, 'tritan', 100), pixel(green, 'tritan', 100))).toBeGreaterThan(distance([...red], [...green]) / 2);
  });

  it('leaves only grey under achromatopsia', () => {
    const [r, g, b] = pixel([30, 160, 220], 'achroma', 100);
    expect(r).toBe(g);
    expect(g).toBe(b);
  });

  it('transforms every pixel of an image', () => {
    const data = Uint8ClampedArray.from([255, 0, 0, 255, 0, 0, 255, 128]);
    expect([...simulate({ data, width: 2, height: 1, deficiency: 'protan', severity: 100 })].slice(0, 4)).toEqual([109, 95, 0, 255]);
    expect(simulate({ data, width: 2, height: 1, deficiency: 'protan', severity: 100 })[7]).toBe(128);
  });
});

describe('names', () => {
  it('names the saved file after the condition, in English', () => {
    expect(conditionSlug('deutan', 100)).toBe('deuteranopia');
    expect(conditionSlug('achroma', 40)).toBe('achromatomaly-40');
    expect(simulatedName('photo.jpg', 'deutan', 100)).toBe('photo-deuteranopia.png');
    expect(simulatedName('chart.v2.png', 'tritan', 60)).toBe('chart.v2-tritanomaly-60.png');
    expect(simulatedName('', 'protan', 100)).toBe('image-protanopia.png');
  });
});
