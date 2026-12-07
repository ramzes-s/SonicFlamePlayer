/**
 * Dynamic Color Extractor for SonicFlame Player
 * Faithful TypeScript implementation of the Python color extractor logic
 * (Pillow/HSV quantize & boost algorithm)
 */

export interface ExtractedColor {
  hex: string;
  rgb: [number, number, number];
  rgbString: string;
  glowString: string;
  subtleString: string;
}

const DEFAULT_COLOR: ExtractedColor = {
  hex: "#fbbf24",
  rgb: [251, 191, 36],
  rgbString: "251, 191, 36",
  glowString: "rgba(251, 191, 36, 0.35)",
  subtleString: "rgba(251, 191, 36, 0.15)",
};

const MIN_V = 0.85;
const MIN_S = 0.70;
const GRAY_THRESHOLD = 0.18;
const MIN_CHROMA = 0.075;
const MIN_COLOR_V = 0.17;
const MIN_COLOR_LUM = 0.015;
const GRAY_COVER_THRESHOLD = 0.04;
const HUE_BIN_COUNT = 36;

function rgbToHsv(r: number, g: number, b: number): [number, number, number] {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const d = max - min;
  let h = 0;
  const s = max === 0 ? 0 : d / max;
  const v = max;

  if (max !== min) {
    switch (max) {
      case r:
        h = (g - b) / d + (g < b ? 6 : 0);
        break;
      case g:
        h = (b - r) / d + 2;
        break;
      case b:
        h = (r - g) / d + 4;
        break;
    }
    h /= 6;
  }
  return [h, s, v];
}

function hsvToRgb(h: number, s: number, v: number): [number, number, number] {
  let r = 0,
    g = 0,
    b = 0;
  const i = Math.floor(h * 6);
  const f = h * 6 - i;
  const p = v * (1 - s);
  const q = v * (1 - f * s);
  const t = v * (1 - (1 - f) * s);

  switch (i % 6) {
    case 0:
      r = v;
      g = t;
      b = p;
      break;
    case 1:
      r = q;
      g = v;
      b = p;
      break;
    case 2:
      r = p;
      g = v;
      b = t;
      break;
    case 3:
      r = p;
      g = q;
      b = v;
      break;
    case 4:
      r = t;
      g = p;
      b = v;
      break;
    case 5:
      r = v;
      g = p;
      b = q;
      break;
  }
  return [Math.round(r * 255), Math.round(g * 255), Math.round(b * 255)];
}

function boostColor(r: number, g: number, b: number): [number, number, number] {
  const [h, s, v] = rgbToHsv(r, g, b);
  if (s >= MIN_S && v >= MIN_V) {
    return [Math.round(r), Math.round(g), Math.round(b)];
  }
  const newS = Math.max(s, MIN_S);
  const newV = Math.max(v, MIN_V);
  return hsvToRgb(h, newS, newV);
}

function toHex(r: number, g: number, b: number): string {
  const toH = (c: number) => Math.max(0, Math.min(255, Math.round(c))).toString(16).padStart(2, "0");
  return `#${toH(r)}${toH(g)}${toH(b)}`;
}

function parseHexRgb(hex: string): [number, number, number] {
  let clean = hex.replace("#", "").trim();
  if (clean.length === 3) {
    clean = clean
      .split("")
      .map((c) => c + c)
      .join("");
  }
  const r = parseInt(clean.substring(0, 2), 16);
  const g = parseInt(clean.substring(2, 4), 16);
  const b = parseInt(clean.substring(4, 6), 16);
  if (Number.isNaN(r) || Number.isNaN(g) || Number.isNaN(b)) {
    return DEFAULT_COLOR.rgb;
  }
  return [r, g, b];
}

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  switch (max) {
    case r:
      h = (g - b) / d + (g < b ? 6 : 0);
      break;
    case g:
      h = (b - r) / d + 2;
      break;
    case b:
      h = (r - g) / d + 4;
      break;
  }
  return [h / 6, s, l];
}

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  if (s <= 0) {
    const v = Math.round(l * 255);
    return [v, v, v];
  }
  const hue2rgb = (p: number, q: number, t: number) => {
    if (t < 0) t += 1;
    if (t > 1) t -= 1;
    if (t < 1 / 6) return p + (q - p) * 6 * t;
    if (t < 1 / 2) return q;
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
    return p;
  };
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  return [
    Math.round(hue2rgb(p, q, h + 1 / 3) * 255),
    Math.round(hue2rgb(p, q, h) * 255),
    Math.round(hue2rgb(p, q, h - 1 / 3) * 255),
  ];
}

/** WCAG 2.1 perceived relative luminance in [0..1] */
export function relativeLuminance(r: number, g: number, b: number): number {
  const lin = (c: number) => {
    const x = c / 255;
    return x <= 0.03928 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export type AccentSoftenMode = "off" | "light" | "strong";

export function normalizeSoftenMode(raw?: string | null): AccentSoftenMode {
  if (raw === "strong") return "strong";
  if (raw === "light" || raw === "true" || raw === "1") return "light";
  return "off";
}

/** Detect overly harsh, neon, blinding, or excessively dark accent colors on dark UI */
export function isHarshAccentColor(
  r: number,
  g: number,
  b: number,
  mode: AccentSoftenMode = "light"
): boolean {
  if (mode === "off") return false;
  const [, sHsl, lHsl] = rgbToHsl(r, g, b);
  const lum = relativeLuminance(r, g, b);
  if (mode === "strong") {
    return sHsl > 0.34 || lum > 0.34 || lHsl > 0.56 || lum < 0.16;
  }
  return sHsl > 0.62 || lum > 0.48 || lHsl > 0.68 || lum < 0.14;
}

/**
 * Transform harsh / overly contrasted colors into balanced, eye-friendly pastel accents
 * while preserving recognizable hue and readable contrast on pure black backgrounds.
 */
export function softenAccentColor(hex: string, mode: AccentSoftenMode = "light"): string {
  if (mode === "off") return hex;

  const [r, g, b] = parseHexRgb(hex);
  if (!isHarshAccentColor(r, g, b, mode)) {
    return toHex(r, g, b);
  }

  const [h, sHsl, lHsl] = rgbToHsl(r, g, b);
  const isStrong = mode === "strong";

  // 1. Soft-knee desaturation compression: strong applies 2x stronger compression
  const sKnee = isStrong ? 0.28 : 0.45;
  const sSlope = isStrong ? 0.21 : 0.42;
  const sMax = isStrong ? 0.46 : 0.64;
  const newS = sHsl > sKnee ? Math.min(sMax, sKnee + (sHsl - sKnee) * sSlope) : sHsl;

  // 2. Clamp HSL lightness into comfortable range
  const lMin = isStrong ? 0.42 : 0.46;
  const lMax = isStrong ? 0.54 : 0.64;
  let newL = lHsl;
  if (newL > lMax) {
    newL = lMax - (newL - lMax) * 0.2;
  } else if (newL < lMin) {
    newL = lMin + (lMin - newL) * 0.15;
  }
  newL = Math.max(lMin, Math.min(lMax, newL));

  // 3. Perceptual WCAG luminance ceiling/floor guard
  const lumMax = isStrong ? 0.29 : 0.42;
  const lumTargetHigh = isStrong ? 0.27 : 0.40;
  const lumMin = isStrong ? 0.15 : 0.16;

  let out = hslToRgb(h, newS, newL);
  for (let i = 0; i < 8; i++) {
    const lum = relativeLuminance(out[0], out[1], out[2]);
    if (lum <= lumMax && lum >= lumMin) break;
    if (lum > lumMax) {
      newL = Math.max(0.28, newL - (lum - lumTargetHigh) * 0.38);
    } else {
      newL = Math.min(0.76, newL + (lumMin + 0.02 - lum) * 0.65);
    }
    out = hslToRgb(h, newS, newL);
  }

  return toHex(out[0], out[1], out[2]);
}

/**
 * Analyze raw RGBA pixel buffer using perceptual hue-family clustering
 * and extract vibrant accent RGB, or return null when the cover is
 * grayscale, black, white, or lacks dominant chromatic color.
 */
export function selectAccentRgbFromPixels(
  data: ArrayLike<number>,
  totalPixels: number
): [number, number, number] | null {
  if (!totalPixels || data.length < 4) return null;

  const bins = Array.from({ length: HUE_BIN_COUNT }, () => ({
    weightSum: 0,
    rSum: 0,
    gSum: 0,
    bSum: 0,
  }));
  let coloredCount = 0;

  for (let i = 0; i < data.length; i += 4) {
    const a = data[i + 3];
    if (a < 128) continue;

    const r = Math.max(0, Math.min(255, data[i]));
    const g = Math.max(0, Math.min(255, data[i + 1]));
    const b = Math.max(0, Math.min(255, data[i + 2]));

    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    const chroma = (max - min) / 255;
    const v = max / 255;
    const s = max > 0 ? (max - min) / max : 0;
    const lum = relativeLuminance(r, g, b);

    // Reject near-black, near-white, and low-chroma muddy shadows / compression noise
    if (v <= MIN_COLOR_V || lum <= MIN_COLOR_LUM || chroma < MIN_CHROMA || s < GRAY_THRESHOLD) {
      continue;
    }
    if ((v >= 0.94 && s < 0.22) || lum >= 0.90) {
      continue;
    }

    coloredCount++;
    const [h] = rgbToHsv(r, g, b);
    const binIdx = Math.floor(h * HUE_BIN_COUNT) % HUE_BIN_COUNT;
    // Perceptual prominence weight without floor inflation so vivid visual elements beat dark fog
    const weight = Math.pow(chroma, 1.6) * Math.pow(v, 1.1) * s;

    bins[binIdx].weightSum += weight;
    bins[binIdx].rSum += r * weight;
    bins[binIdx].gSum += g * weight;
    bins[binIdx].bSum += b * weight;
  }

  if (coloredCount / totalPixels < GRAY_COVER_THRESHOLD) {
    return null;
  }

  // Smooth over adjacent circular hue bins so gradients (fire, sunsets, neon) merge cleanly
  let bestIdx = -1;
  let bestWinScore = -1;
  for (let i = 0; i < HUE_BIN_COUNT; i++) {
    const prev = (i - 1 + HUE_BIN_COUNT) % HUE_BIN_COUNT;
    const next = (i + 1) % HUE_BIN_COUNT;
    const winScore = 0.45 * bins[prev].weightSum + bins[i].weightSum + 0.45 * bins[next].weightSum;
    if (winScore > bestWinScore) {
      bestWinScore = winScore;
      bestIdx = i;
    }
  }

  if (bestIdx < 0 || bins[bestIdx].weightSum <= 0) {
    return null;
  }

  const prev = (bestIdx - 1 + HUE_BIN_COUNT) % HUE_BIN_COUNT;
  const next = (bestIdx + 1) % HUE_BIN_COUNT;
  const totalWeight =
    0.5 * bins[prev].weightSum + bins[bestIdx].weightSum + 0.5 * bins[next].weightSum;
  if (totalWeight <= 0) return null;

  const avgR = (0.5 * bins[prev].rSum + bins[bestIdx].rSum + 0.5 * bins[next].rSum) / totalWeight;
  const avgG = (0.5 * bins[prev].gSum + bins[bestIdx].gSum + 0.5 * bins[next].gSum) / totalWeight;
  const avgB = (0.5 * bins[prev].bSum + bins[bestIdx].bSum + 0.5 * bins[next].bSum) / totalWeight;

  const boosted = boostColor(avgR, avgG, avgB);
  const finalLum = relativeLuminance(boosted[0], boosted[1], boosted[2]);
  if (finalLum <= 0.015 || finalLum >= 0.94) {
    return null;
  }
  return boosted;
}

/**
 * Extract vibrant accent color from an image element or image URL.
 * Returns null if the color cannot be determined or the cover is grayscale/black/white.
 */
export async function extractAccentColorFromImage(
  imageSource: HTMLImageElement | string
): Promise<ExtractedColor | null> {
  return new Promise((resolve) => {
    let img: HTMLImageElement;

    const process = (image: HTMLImageElement) => {
      try {
        const canvas = document.createElement("canvas");
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        if (!ctx) {
          resolve(null);
          return;
        }

        const size = 64;
        canvas.width = size;
        canvas.height = size;
        ctx.drawImage(image, 0, 0, size, size);

        const imageData = ctx.getImageData(0, 0, size, size);
        const finalRgb = selectAccentRgbFromPixels(imageData.data, size * size);
        if (!finalRgb) {
          resolve(null);
          return;
        }

        const hex = toHex(...finalRgb);
        const rgbString = `${finalRgb[0]}, ${finalRgb[1]}, ${finalRgb[2]}`;
        const colorResult: ExtractedColor = {
          hex,
          rgb: finalRgb,
          rgbString,
          glowString: `rgba(${rgbString}, 0.35)`,
          subtleString: `rgba(${rgbString}, 0.15)`,
        };

        resolve(colorResult);
      } catch (err) {
        console.warn("Color extraction error:", err);
        resolve(null);
      }
    };

    if (typeof imageSource === "string") {
      img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => process(img);
      img.onerror = () => resolve(null);
      img.src = imageSource;
    } else {
      if (imageSource.complete && imageSource.naturalWidth > 0) {
        process(imageSource);
      } else {
        imageSource.onload = () => process(imageSource);
        imageSource.onerror = () => resolve(null);
      }
    }
  });
}

/**
 * Apply the dynamic accent color to the document root CSS variables
 */
export function applyThemeAccent(color: ExtractedColor): void {
  const root = document.documentElement;
  root.style.setProperty("--accent-color", color.hex);
  root.style.setProperty("--accent-color-rgb", color.rgbString);
  root.style.setProperty("--accent-glow", color.glowString);
  root.style.setProperty("--accent-subtle", color.subtleString);
}
