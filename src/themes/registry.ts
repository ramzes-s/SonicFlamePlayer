export type ThemeId =
  | "oled-black"
  | "nord-glass"
  | "daylight-studio"
  | "sapphire-glass"
  | "forest-ash"
  | "milk-blush"
  | "monochrome-noir"
  | "crimson-gloss";

export interface ThemeDefinition {
  id: ThemeId;
  name: string;
  description: string;
  scheme: "dark" | "light";
  windowBgRgb: [number, number, number];
  defaultAccent: string;
  previewColors: [string, string, string];
}

export const DEFAULT_THEME_ID: ThemeId = "oled-black";

export const THEME_REGISTRY: ThemeDefinition[] = [
  {
    id: "oled-black",
    name: "OLED Black",
    description: "Классический глубокий чёрный интерфейс со строгой геометрией",
    scheme: "dark",
    windowBgRgb: [0, 0, 0],
    defaultAccent: "#fbbf24",
    previewColors: ["#000000", "#121212", "#fbbf24"],
  },
  {
    id: "nord-glass",
    name: "Nordic Frosted Glass",
    description: "Тёмный сланец, мягкие скругления и полупрозрачные панели",
    scheme: "dark",
    windowBgRgb: [15, 20, 28],
    defaultAccent: "#88c0d0",
    previewColors: ["#0f141c", "#1b2433", "#88c0d0"],
  },
  {
    id: "daylight-studio",
    name: "Daylight Studio",
    description: "Светлая студийная тема с тёплым бумажным фоном",
    scheme: "light",
    windowBgRgb: [243, 241, 236],
    defaultAccent: "#d97706",
    previewColors: ["#f3f1ec", "#ffffff", "#d97706"],
  },
  {
    id: "sapphire-glass",
    name: "Sapphire Glass",
    description: "Стеклянный синий интерфейс с блюром, мягкими градиентами и глубиной",
    scheme: "dark",
    windowBgRgb: [8, 18, 36],
    defaultAccent: "#38bdf8",
    previewColors: ["#081224", "#122648", "#38bdf8"],
  },
  {
    id: "forest-ash",
    name: "Emerald & Ash",
    description: "Глубокий изумруд и пепельный глянец с парящей капсулой навигации и витриной трека",
    scheme: "dark",
    windowBgRgb: [4, 28, 20],
    defaultAccent: "#10b981",
    previewColors: ["#042419", "#5c6460", "#10b981"],
  },
  {
    id: "milk-blush",
    name: "Milk & Blush",
    description: "Воздушный молочно-розовый градиент с блюром, горизонтальной сценой и бесшовным дизайном",
    scheme: "light",
    windowBgRgb: [252, 243, 246],
    defaultAccent: "#e06c8e",
    previewColors: ["#fdf7f9", "#f8d8e2", "#e06c8e"],
  },
  {
    id: "monochrome-noir",
    name: "Monochrome Noir",
    description: "Принудительный чёрно-белый глянец: плейлист слева, визуализация над обложкой, док снизу",
    scheme: "dark",
    windowBgRgb: [10, 10, 12],
    defaultAccent: "#ffffff",
    previewColors: ["#09090a", "#1c1c1f", "#ffffff"],
  },
  {
    id: "crimson-gloss",
    name: "Crimson Gloss",
    description: "Тёмный глянцевый градиент #f50a3a без рамок: Hero-сцена сверху и широкий плейлист снизу",
    scheme: "dark",
    windowBgRgb: [16, 4, 8],
    defaultAccent: "#f50a3a",
    previewColors: ["#080204", "#24060f", "#f50a3a"],
  },
];

export function normalizeThemeId(raw?: string | null): ThemeId {
  if (
    raw === "nord-glass" ||
    raw === "daylight-studio" ||
    raw === "sapphire-glass" ||
    raw === "forest-ash" ||
    raw === "milk-blush" ||
    raw === "monochrome-noir" ||
    raw === "crimson-gloss" ||
    raw === "oled-black"
  ) {
    return raw;
  }
  return DEFAULT_THEME_ID;
}

export function getThemeById(id?: string | null): ThemeDefinition {
  const norm = normalizeThemeId(id);
  return THEME_REGISTRY.find((t) => t.id === norm) || THEME_REGISTRY[0];
}

export function computeContrastTextForHex(hex: string): "#000000" | "#ffffff" {
  let clean = (hex || "").replace("#", "").trim();
  if (clean.length === 3) {
    clean = clean
      .split("")
      .map((c) => c + c)
      .join("");
  }
  const r = parseInt(clean.substring(0, 2), 16);
  const g = parseInt(clean.substring(2, 4), 16);
  const b = parseInt(clean.substring(4, 6), 16);
  if (isNaN(r) || isNaN(g) || isNaN(b)) return "#000000";
  const yiq = (r * 299 + g * 587 + b * 114) / 1000;
  return yiq >= 145 ? "#000000" : "#ffffff";
}

export function applyThemeToDocument(themeId?: string | null): ThemeDefinition {
  const def = getThemeById(themeId);
  document.documentElement.setAttribute("data-theme", def.id);
  try {
    localStorage.setItem("sf_ui_theme", def.id);
  } catch {}
  return def;
}
