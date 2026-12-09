import { getCurrentWindow } from "@tauri-apps/api/window";
import { computeContrastTextForHex } from "../themes/registry";

/**
 * Закрывает текущее подокно Tauri с небольшой задержкой для доставки IPC-событий.
 */
export async function closeCurrentSubwindow(delayMs: number = 0): Promise<void> {
  try {
    const win = getCurrentWindow();
    if (delayMs > 0) {
      await new Promise((r) => setTimeout(r, delayMs));
    }
    try {
      await win.close();
    } catch {
      await win.destroy();
    }
  } catch {
    try {
      window.close();
    } catch {
      // ignore
    }
  }
}

/**
 * Применяет акцентный цвет и его производные CSS-переменные к document.documentElement.
 */
export function applyAccentColorCssVars(hex: string): void {
  if (!hex) return;
  document.documentElement.style.setProperty("--accent-color", hex);
  let clean = hex.replace("#", "");
  if (clean.length === 3) {
    clean = clean.split("").map((c) => c + c).join("");
  }
  const r = parseInt(clean.substring(0, 2), 16) || 251;
  const g = parseInt(clean.substring(2, 4), 16) || 191;
  const b = parseInt(clean.substring(4, 6), 16) || 36;
  document.documentElement.style.setProperty("--accent-color-rgb", `${r}, ${g}, ${b}`);
  document.documentElement.style.setProperty("--accent-glow", `rgba(${r}, ${g}, ${b}, 0.35)`);
  document.documentElement.style.setProperty("--accent-subtle", `rgba(${r}, ${g}, ${b}, 0.12)`);
  document.documentElement.style.setProperty("--sf-text-on-accent", computeContrastTextForHex(hex));
}
