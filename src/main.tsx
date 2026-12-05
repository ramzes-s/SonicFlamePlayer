import React from "react";
import ReactDOM from "react-dom/client";
import WindowRouter from "./WindowRouter";
import "./styles/tokens.css";
import "./styles/themes.css";
import "./styles/loaders.css";
import "./index.css";
import { applyThemeToDocument } from "./themes/registry";

if (!document.documentElement.getAttribute("data-theme")) {
  try {
    const cachedTheme = localStorage.getItem("sf_ui_theme");
    if (cachedTheme) {
      applyThemeToDocument(cachedTheme);
    } else {
      applyThemeToDocument("oled-black");
    }
  } catch {
    applyThemeToDocument("oled-black");
  }
}

// Disable default WebView2 context menu everywhere except inside text inputs/areas
window.addEventListener("contextmenu", (e) => {
  const target = e.target as HTMLElement | null;
  if (!target || !target.closest("input, textarea, [contenteditable='true']")) {
    e.preventDefault();
  }
});

// Prevent double click on title bars / window headers from maximizing windows
window.addEventListener("dblclick", (e) => {
  const target = e.target as HTMLElement | null;
  if (target && target.closest("[data-tauri-drag-region], header, .titlebar, .tag-modal-header, .settings-modal-header, .folder-nav-titlebar, .eq-modal-titlebar, .library-title-bar, .downloader-header, .ym-downloader-header, .playlists-modal-header")) {
    e.preventDefault();
    e.stopPropagation();
  }
}, true);

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <WindowRouter />
  </React.StrictMode>
);
