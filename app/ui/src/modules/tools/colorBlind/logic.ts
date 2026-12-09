// Simulating colour vision deficiencies. Protan, deutan and tritan use the matrices of Machado, Oliveira & Fernandes
// (2009), the physiologically based model most tools use, at the paper's severities 0.0–1.0 in steps of 0.1 (linear
// interpolation between them). They apply to linear RGB, so each pixel is decoded from sRGB (a 256-entry table),
// multiplied, clamped and encoded back (a 4096-entry table, fine enough that every byte comes back as itself).
// Achromatopsia is the pixel's luminance (Rec. 709 weights, in linear RGB); a milder severity blends towards it.

export type Deficiency = 'protan' | 'deutan' | 'tritan' | 'achroma';
export const DEFICIENCIES: readonly Deficiency[] = ['protan', 'deutan', 'tritan', 'achroma'];

/** Severity in %, as the option offers it: 100 is the full deficiency (-opia), less a milder form (-anomaly). */
export const SEVERITIES: readonly number[] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];

/** The longest side an image is simulated at: larger ones are shrunk to it first. */
export const MAX_SIDE = 4096;

/** A 3 × 3 matrix, row by row: [R', G', B'] = M · [R, G, B]. */
export type Matrix3 = readonly [readonly [number, number, number], readonly [number, number, number], readonly [number, number, number]];

const IDENTITY: Matrix3 = [
  [1, 0, 0],
  [0, 1, 0],
  [0, 0, 1],
];

/**
 * Machado, G. M., Oliveira, M. M. & Fernandes, L. A. F. (2009). "A Physiologically-based Model for Simulation of
 * Color Vision Deficiency". IEEE Transactions on Visualization and Computer Graphics 15(6), 1291–1298. The matrices
 * the paper publishes for severities 0.0, 0.1, … 1.0 (index = severity × 10), with its six decimals; checked against
 * the copy in the colour-science library (colour.blindness). Every row sums to 1 (± 1e-6), so white stays white.
 */
export const MACHADO: Record<Exclude<Deficiency, 'achroma'>, readonly Matrix3[]> = {
  protan: [
    IDENTITY,
    [[0.856167, 0.182038, -0.038205], [0.029342, 0.955115, 0.015544], [-0.002880, -0.001563, 1.004443]],
    [[0.734766, 0.334872, -0.069637], [0.051840, 0.919198, 0.028963], [-0.004928, -0.004209, 1.009137]],
    [[0.630323, 0.465641, -0.095964], [0.069181, 0.890046, 0.040773], [-0.006308, -0.007724, 1.014032]],
    [[0.539009, 0.579343, -0.118352], [0.082546, 0.866121, 0.051332], [-0.007136, -0.011959, 1.019095]],
    [[0.458064, 0.679578, -0.137642], [0.092785, 0.846313, 0.060902], [-0.007494, -0.016807, 1.024301]],
    [[0.385450, 0.769005, -0.154455], [0.100526, 0.829802, 0.069673], [-0.007442, -0.022190, 1.029632]],
    [[0.319627, 0.849633, -0.169261], [0.106241, 0.815969, 0.077790], [-0.007025, -0.028051, 1.035076]],
    [[0.259411, 0.923008, -0.182420], [0.110296, 0.804340, 0.085364], [-0.006276, -0.034346, 1.040622]],
    [[0.203876, 0.990338, -0.194214], [0.112975, 0.794542, 0.092483], [-0.005222, -0.041043, 1.046265]],
    [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]],
  ],
  deutan: [
    IDENTITY,
    [[0.866435, 0.177704, -0.044139], [0.049567, 0.939063, 0.011370], [-0.003453, 0.007233, 0.996220]],
    [[0.760729, 0.319078, -0.079807], [0.090568, 0.889315, 0.020117], [-0.006027, 0.013325, 0.992702]],
    [[0.675425, 0.433850, -0.109275], [0.125303, 0.847755, 0.026942], [-0.007950, 0.018572, 0.989378]],
    [[0.605511, 0.528560, -0.134071], [0.155318, 0.812366, 0.032316], [-0.009376, 0.023176, 0.986200]],
    [[0.547494, 0.607765, -0.155259], [0.181692, 0.781742, 0.036566], [-0.010410, 0.027275, 0.983136]],
    [[0.498864, 0.674741, -0.173604], [0.205199, 0.754872, 0.039929], [-0.011131, 0.030969, 0.980162]],
    [[0.457771, 0.731899, -0.189670], [0.226409, 0.731012, 0.042579], [-0.011595, 0.034333, 0.977261]],
    [[0.422823, 0.781057, -0.203881], [0.245752, 0.709602, 0.044646], [-0.011843, 0.037423, 0.974421]],
    [[0.392952, 0.823610, -0.216562], [0.263559, 0.690210, 0.046232], [-0.011910, 0.040281, 0.971630]],
    [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]],
  ],
  tritan: [
    IDENTITY,
    [[0.926670, 0.092514, -0.019184], [0.021191, 0.964503, 0.014306], [0.008437, 0.054813, 0.936750]],
    [[0.895720, 0.133330, -0.029050], [0.029997, 0.945400, 0.024603], [0.013027, 0.104707, 0.882266]],
    [[0.905871, 0.127791, -0.033662], [0.026856, 0.941251, 0.031893], [0.013410, 0.148296, 0.838294]],
    [[0.948035, 0.089490, -0.037526], [0.014364, 0.946792, 0.038844], [0.010853, 0.193991, 0.795156]],
    [[1.017277, 0.027029, -0.044306], [-0.006113, 0.958479, 0.047634], [0.006379, 0.248708, 0.744913]],
    [[1.104996, -0.046633, -0.058363], [-0.032137, 0.971635, 0.060503], [0.001336, 0.317922, 0.680742]],
    [[1.193214, -0.109812, -0.083402], [-0.058496, 0.979410, 0.079086], [-0.002346, 0.403492, 0.598854]],
    [[1.257728, -0.139648, -0.118081], [-0.078003, 0.975409, 0.102594], [-0.003316, 0.501214, 0.502102]],
    [[1.278864, -0.125333, -0.153531], [-0.084748, 0.957674, 0.127074], [-0.000989, 0.601151, 0.399838]],
    [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]],
  ],
};

/** Relative luminance of linear RGB (Rec. 709 / sRGB primaries). */
export const LUMINANCE = [0.2126, 0.7152, 0.0722] as const;

const lerp = (a: number, b: number, t: number) => a + (b - a) * t;
const mix = (a: Matrix3, b: Matrix3, t: number): Matrix3 =>
  a.map((row, r) => row.map((v, c) => lerp(v, b[r][c], t))) as unknown as Matrix3;

/** The matrix for `deficiency` at `severity` (0–1): the paper's, or between its two nearest steps. */
export function matrixFor(deficiency: Deficiency, severity: number): Matrix3 {
  const s = Math.min(1, Math.max(0, severity));
  if (deficiency === 'achroma') {
    const grey: Matrix3 = [LUMINANCE, LUMINANCE, LUMINANCE];
    return mix(IDENTITY, grey, s);
  }
  const table = MACHADO[deficiency];
  const at = s * 10;
  const i = Math.min(9, Math.floor(at));
  return mix(table[i], table[i + 1], at - i);
}

/** sRGB (0–255) → linear light (0–1), by IEC 61966-2-1. */
function decode(v: number): number {
  const c = v / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/** Linear light (0–1) → sRGB (0–1). */
function encode(l: number): number {
  return l <= 0.0031308 ? l * 12.92 : 1.055 * l ** (1 / 2.4) - 0.055;
}

/** Linear light for every sRGB byte. */
export const SRGB_TO_LINEAR = Float64Array.from({ length: 256 }, (_, v) => decode(v));

export const ENCODE_STEPS = 4096;
/** The sRGB byte for linear light `i / (ENCODE_STEPS - 1)`. */
export const LINEAR_TO_SRGB = Uint8Array.from({ length: ENCODE_STEPS }, (_, i) => Math.round(encode(i / (ENCODE_STEPS - 1)) * 255));

/** The sRGB byte for linear light `l`, clamped into 0–1. */
export function toSrgb(l: number): number {
  if (!(l > 0)) return 0;
  if (l >= 1) return 255;
  return LINEAR_TO_SRGB[(l * (ENCODE_STEPS - 1) + 0.5) | 0];
}

export interface SimulateInput {
  /** RGBA, `width` × `height`. */
  data: Uint8ClampedArray;
  width: number;
  height: number;
  deficiency: Deficiency;
  /** In %, 0–100. */
  severity: number;
}

/**
 * The pixels as seen with the deficiency; alpha is kept. Each matrix entry times each byte's linear value is
 * tabulated first, so a pixel costs nine lookups and six additions.
 */
export function simulate({ data, deficiency, severity }: SimulateInput): Uint8ClampedArray<ArrayBuffer> {
  const m = matrixFor(deficiency, severity / 100);
  const t = m.flatMap((row) => row.map((k) => SRGB_TO_LINEAR.map((l) => k * l)));
  const [t00, t01, t02, t10, t11, t12, t20, t21, t22] = t;
  const out = new Uint8ClampedArray(data.length);
  for (let i = 0; i < data.length; i += 4) {
    const r = data[i];
    const g = data[i + 1];
    const b = data[i + 2];
    out[i] = toSrgb(t00[r] + t01[g] + t02[b]);
    out[i + 1] = toSrgb(t10[r] + t11[g] + t12[b]);
    out[i + 2] = toSrgb(t20[r] + t21[g] + t22[b]);
    out[i + 3] = data[i + 3];
  }
  return out;
}

/** The condition's name for file names, in English whatever the language: "deuteranopia", "deuteranomaly-60". */
const LATIN: Record<Deficiency, [string, string]> = {
  protan: ['protanopia', 'protanomaly'],
  deutan: ['deuteranopia', 'deuteranomaly'],
  tritan: ['tritanopia', 'tritanomaly'],
  achroma: ['achromatopsia', 'achromatomaly'],
};

export const conditionSlug = (deficiency: Deficiency, severity: number) =>
  severity >= 100 ? LATIN[deficiency][0] : `${LATIN[deficiency][1]}-${severity}`;

/** `photo.jpg` → `photo-deuteranopia.png`. */
export function simulatedName(name: string, deficiency: Deficiency, severity: number): string {
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name || 'image';
  return `${stem}-${conditionSlug(deficiency, severity)}.png`;
}
