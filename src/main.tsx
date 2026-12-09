import React from "react";
import ReactDOM from "react-dom/client";
import WindowRouter from "./WindowRouter";
import "./styles/tokens.css";
import "./styles/themes.css";
import "./styles/loaders.css";
import "./index.css";
import { applyThemeToDocument } from "./themes/registry";
import { invokeLogFrontendError } from "./utils/audioBridge";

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

// Global frontend error logging (persisted to errors.log on backend, max 300 lines)
window.addEventListener("error", (ev) => {
  const loc = ev.filename ? `${ev.filename}:${ev.lineno}:${ev.colno}` : "window";
  const msg = ev.error?.stack || ev.message || "Unknown error";
  invokeLogFrontendError(loc, String(msg));
});

window.addEventListener("unhandledrejection", (ev) => {
  const reason = ev.reason;
  const msg = reason instanceof Error ? (reason.stack || reason.message) : String(reason);
  invokeLogFrontendError("unhandledrejection", msg);
});

const origConsoleError = console.error.bind(console);
console.error = (...args: unknown[]) => {
  origConsoleError(...args);
  try {
    const text = args
      .map((a) => (a instanceof Error ? (a.stack || a.message) : typeof a === "string" ? a : JSON.stringify(a)))
      .join(" ");
    if (text && !text.includes("log_frontend_error_cmd")) {
      invokeLogFrontendError("console.error", text);
    }
  } catch {
    // ignore serialization errors
  }
};

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <WindowRouter />
  </React.StrictMode>
);
