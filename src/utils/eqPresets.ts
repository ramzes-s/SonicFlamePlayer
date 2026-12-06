export const EQ_FREQUENCIES = [
  "31 Hz",
  "62 Hz",
  "125 Hz",
  "250 Hz",
  "500 Hz",
  "1 kHz",
  "2 kHz",
  "4 kHz",
  "8 kHz",
  "16 kHz",
];

export const EQ_PRESETS: Record<string, number[]> = {
  Flat: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
  Rock: [4.5, 3.0, 1.5, 0.0, -1.0, -0.5, 1.5, 3.0, 4.0, 4.5],
  Metal: [5.5, 4.0, 2.0, -0.5, -2.5, -1.0, 2.0, 4.5, 5.5, 6.0],
  Pop: [-1.0, 1.5, 3.5, 4.0, 3.0, 0.0, -1.0, -1.5, 1.0, 2.0],
  Jazz: [3.0, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.5, 2.5, 3.0],
  Classical: [4.0, 3.0, 2.5, 2.0, -1.0, -1.0, 0.0, 2.0, 3.0, 3.5],
  Electronic: [5.0, 4.5, 2.0, 0.0, -1.5, 2.0, 1.0, 2.0, 4.5, 5.0],
  Acoustic: [3.5, 2.5, 1.5, 1.0, 1.0, 1.5, 2.5, 3.5, 3.0, 2.5],
  "Bass Boost": [7.0, 6.0, 4.5, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
  Vocal: [-2.0, -1.5, -0.5, 2.0, 4.0, 4.5, 3.0, 1.5, 0.0, -1.0],
};

export const MAX_CUSTOM_EQ_PRESETS = 20;
export const CUSTOM_PRESETS_SETTING_KEY = "eq_custom_presets";
export const ACTIVE_PRESET_SETTING_KEY = "eq_active_preset";
export const DEFAULT_PRESET_SETTING_KEY = "eq_default_preset";
export const DEFAULT_GAINS_SETTING_KEY = "eq_default_gains";
export const GENRE_MAPPINGS_SETTING_KEY = "eq_genre_mappings";

export const STANDARD_EQ_GENRES: string[] = [
  "Rock",
  "Metal",
  "Pop",
  "Jazz",
  "Blues",
  "Classical",
  "Electronic",
  "Dance",
  "EDM",
  "Techno",
  "House",
  "Trance",
  "Drum & Bass",
  "Acoustic",
  "Folk",
  "Country",
  "Hip-Hop",
  "Rap",
  "Punk",
  "Alternative",
  "Indie",
  "Рок",
  "Метал",
  "Поп",
  "Джаз",
  "Классика",
  "Электроника",
  "Рэп",
  "Шансон",
];

export interface CustomEqPreset {
  name: string;
  gains: number[];
}

export type EqPresetRefType = "builtin" | "custom";

export interface GenreEqMapping {
  genre: string;
  presetType: EqPresetRefType;
  presetName: string;
}

export type EqActivePresetId = "unsaved" | `builtin:${string}` | `custom:${string}`;

export function normalizeEqGains(gains: number[]): number[] {
  return Array.from({ length: 10 }, (_, i) => {
    const raw = Number(gains[i] ?? 0);
    return Number.isFinite(raw) ? Number(raw.toFixed(1)) : 0;
  });
}

export function gainsMatch(a: number[], b: number[]): boolean {
  if (a.length !== 10 || b.length !== 10) return false;
  return a.every((val, i) => Math.abs(val - (b[i] ?? 0)) < 0.05);
}

export function parseCustomEqPresets(raw?: string): CustomEqPreset[] {
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const seen = new Set<string>();
    const result: CustomEqPreset[] = [];
    for (const item of parsed) {
      if (
        !item ||
        typeof item.name !== "string" ||
        !item.name.trim() ||
        !Array.isArray(item.gains) ||
        item.gains.length !== 10
      ) {
        continue;
      }
      const trimmed = item.name.trim();
      const key = trimmed.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      result.push({
        name: trimmed,
        gains: normalizeEqGains(item.gains),
      });
      if (result.length >= MAX_CUSTOM_EQ_PRESETS) break;
    }
    return result;
  } catch {
    return [];
  }
}

export function parseGenreEqMappings(raw?: string): GenreEqMapping[] {
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    const seen = new Set<string>();
    const result: GenreEqMapping[] = [];
    for (const item of parsed) {
      if (
        !item ||
        typeof item.genre !== "string" ||
        !item.genre.trim() ||
        (item.presetType !== "builtin" && item.presetType !== "custom") ||
        typeof item.presetName !== "string" ||
        !item.presetName.trim()
      ) {
        continue;
      }
      const genre = item.genre.trim();
      const key = genre.toLowerCase();
      if (seen.has(key)) continue;
      seen.add(key);
      result.push({
        genre,
        presetType: item.presetType,
        presetName: item.presetName.trim(),
      });
    }
    return result;
  } catch {
    return [];
  }
}

export function resolvePresetGainsByRef(
  presetType: EqPresetRefType,
  presetName: string,
  customPresets: CustomEqPreset[]
): number[] | null {
  if (presetType === "builtin") {
    const found = EQ_PRESETS[presetName];
    return found ? [...found] : null;
  }
  const foundCustom = customPresets.find(
    (p) => p.name.toLowerCase() === presetName.toLowerCase()
  );
  return foundCustom ? [...foundCustom.gains] : null;
}

export function inferInitialActivePreset(
  gains: number[],
  savedActivePreset: string | undefined,
  customPresets: CustomEqPreset[]
): EqActivePresetId {
  if (savedActivePreset === "unsaved") {
    return "unsaved";
  }
  if (savedActivePreset?.startsWith("builtin:")) {
    const name = savedActivePreset.slice("builtin:".length);
    if (EQ_PRESETS[name] && gainsMatch(gains, EQ_PRESETS[name])) {
      return `builtin:${name}`;
    }
  }
  if (savedActivePreset?.startsWith("custom:")) {
    const name = savedActivePreset.slice("custom:".length);
    const custom = customPresets.find((p) => p.name.toLowerCase() === name.toLowerCase());
    if (custom && gainsMatch(gains, custom.gains)) {
      return `custom:${custom.name}`;
    }
  }

  for (const [name, presetGains] of Object.entries(EQ_PRESETS)) {
    if (gainsMatch(gains, presetGains)) {
      return `builtin:${name}`;
    }
  }
  for (const custom of customPresets) {
    if (gainsMatch(gains, custom.gains)) {
      return `custom:${custom.name}`;
    }
  }
  return "unsaved";
}

export interface PresetGenreGroup {
  key: string;
  presetType: EqPresetRefType;
  presetName: string;
  genres: string[];
}

export function getPresetGroupKey(presetType: EqPresetRefType, presetName: string): string {
  return `${presetType}:${presetName.trim().toLowerCase()}`;
}

export function groupMappingsByPreset(mappings: GenreEqMapping[]): PresetGenreGroup[] {
  const order: PresetGenreGroup[] = [];
  const byKey = new Map<string, PresetGenreGroup>();
  for (const m of mappings) {
    const key = getPresetGroupKey(m.presetType, m.presetName);
    let grp = byKey.get(key);
    if (!grp) {
      grp = {
        key,
        presetType: m.presetType,
        presetName: m.presetName,
        genres: [],
      };
      byKey.set(key, grp);
      order.push(grp);
    }
    grp.genres.push(m.genre);
  }
  return order;
}

export function getPrimaryGenre(genres?: string[] | null): string {
  if (!genres || genres.length === 0) return "";
  return genres.find((g) => typeof g === "string" && g.trim().length > 0)?.trim() || "";
}

export function resolveDefaultPresetState(
  defaultPresetId: string | undefined,
  defaultGains: number[] | undefined,
  customPresets: CustomEqPreset[]
): { gains: number[]; activePreset: EqActivePresetId } {
  if (defaultPresetId === "unsaved") {
    const normalized =
      Array.isArray(defaultGains) && defaultGains.length === 10
        ? normalizeEqGains(defaultGains)
        : [...EQ_PRESETS.Flat];
    return { gains: normalized, activePreset: "unsaved" };
  }
  if (defaultPresetId?.startsWith("builtin:")) {
    const name = defaultPresetId.slice("builtin:".length);
    if (EQ_PRESETS[name]) {
      return { gains: [...EQ_PRESETS[name]], activePreset: `builtin:${name}` };
    }
  }
  if (defaultPresetId?.startsWith("custom:")) {
    const name = defaultPresetId.slice("custom:".length);
    const matchedCustom = customPresets.find(
      (p) => p.name.toLowerCase() === name.toLowerCase()
    );
    if (matchedCustom) {
      return {
        gains: [...matchedCustom.gains],
        activePreset: `custom:${matchedCustom.name}`,
      };
    }
    if (Array.isArray(defaultGains) && defaultGains.length === 10) {
      return { gains: normalizeEqGains(defaultGains), activePreset: "unsaved" };
    }
  }
  return { gains: [...EQ_PRESETS.Flat], activePreset: "builtin:Flat" };
}

export function resolveAutoGenrePreset(
  genres: string[],
  mappings: GenreEqMapping[],
  customPresets: CustomEqPreset[]
): { gains: number[]; activePreset: EqActivePresetId } | null {
  const firstGenre = getPrimaryGenre(genres);
  if (!firstGenre) return null;

  const cleanFirst = firstGenre.toLowerCase();

  // Only explicit user-defined mappings for the track's first (primary) genre are applied.
  // Unmapped genres must NOT auto-select built-in presets by keyword.
  const mapping = mappings.find((m) => m.genre.trim().toLowerCase() === cleanFirst);
  if (!mapping) return null;

  if (mapping.presetType === "custom") {
    const matchedCustom = customPresets.find(
      (p) => p.name.toLowerCase() === mapping.presetName.toLowerCase()
    );
    if (matchedCustom) {
      return {
        gains: [...matchedCustom.gains],
        activePreset: `custom:${matchedCustom.name}`,
      };
    }
    return null;
  }

  const resolvedGains = resolvePresetGainsByRef(
    mapping.presetType,
    mapping.presetName,
    customPresets
  );
  if (resolvedGains) {
    return {
      gains: resolvedGains,
      activePreset: `builtin:${mapping.presetName}`,
    };
  }

  return null;
}
