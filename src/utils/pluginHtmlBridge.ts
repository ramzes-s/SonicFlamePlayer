export const PLUGIN_THEME_VAR_NAMES = [
  "--sf-bg-base",
  "--sf-bg-panel",
  "--sf-bg-surface",
  "--sf-bg-elevated",
  "--sf-bg-input",
  "--sf-bg-hover",
  "--sf-bg-active",
  "--sf-bg-overlay",
  "--sf-bg-card",
  "--sf-dropdown-bg",
  "--sf-card-bg",
  "--sf-card-border",
  "--sf-card-shadow",
  "--sf-backdrop-blur",
  "--sf-text-primary",
  "--sf-text-secondary",
  "--sf-text-muted",
  "--sf-text-dim",
  "--sf-text-on-accent",
  "--sf-text-danger",
  "--sf-text-success",
  "--sf-border-subtle",
  "--sf-border-default",
  "--sf-border-strong",
  "--sf-pill-bg",
  "--sf-pill-border",
  "--sf-pill-text",
  "--sf-pill-lossless-bg",
  "--sf-pill-lossless-border",
  "--sf-pill-lossless-text",
  "--sf-radius-xs",
  "--sf-radius-sm",
  "--sf-radius-md",
  "--sf-radius-lg",
  "--sf-radius-pill",
  "--sf-shadow-card",
  "--sf-shadow-modal",
  "--sf-scrollbar-thumb",
  "--sf-scrollbar-thumb-hover",
  "--sf-loader-track",
  "--sf-loader-highlight",
  "--sf-danger",
  "--sf-danger-bg",
  "--sf-danger-border",
  "--sf-widget-bg",
  "--sf-widget-card-bg",
  "--sf-widget-card-border",
  "--sf-widget-card-shadow",
  "--sf-widget-card-radius",
  "--sf-widget-control-bg",
  "--sf-widget-control-border",
  "--sf-widget-control-radius",
  "--sf-widget-btn-bg",
  "--sf-widget-btn-hover-bg",
  "--sf-widget-btn-border",
  "--sf-widget-btn-text",
  "--sf-widget-transition",
] as const;

export interface PluginThemeSnapshot {
  accent: string;
  accentRgb: string;
  colorScheme: string;
  vars: Record<string, string>;
}

export function collectThemeVars(): Record<string, string> {
  const style = getComputedStyle(document.documentElement);
  const vars: Record<string, string> = {};
  for (const name of PLUGIN_THEME_VAR_NAMES) {
    const val = style.getPropertyValue(name).trim();
    if (val) vars[name] = val;
  }
  return vars;
}

export function readCurrentThemeSnapshot(): PluginThemeSnapshot {
  const style = getComputedStyle(document.documentElement);
  const accent = style.getPropertyValue("--accent-color").trim() || "#fbbf24";
  const accentRgb = style.getPropertyValue("--accent-color-rgb").trim() || "251, 191, 36";
  const colorScheme = style.colorScheme === "light" ? "light" : "dark";
  const vars = collectThemeVars();
  return { accent, accentRgb, colorScheme, vars };
}

export function buildInjectedPluginHtml(
  rawHtml: string,
  theme: PluginThemeSnapshot,
  mountSlot: string | null = null
): string {
  const varsCss = Object.entries(theme.vars)
    .map(([k, v]) => `    ${k}: ${v};`)
    .join("\n");
  const isEmbeddedSlot = Boolean(mountSlot);
  const bgCss = isEmbeddedSlot ? "transparent" : "var(--sf-widget-bg, transparent)";
  const slotJson = mountSlot ? JSON.stringify(mountSlot) : "null";

  const sdkInject = `
<style>
  :root {
    color-scheme: ${theme.colorScheme};
    --accent-color: ${theme.accent};
    --accent-color-rgb: ${theme.accentRgb};
${varsCss}
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: 100%;
    height: 100%;
    background: ${bgCss} !important;
    color: var(--sf-text-primary, #f4f4f5);
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    user-select: none;
    -webkit-user-select: none;
  }
  button, a, [role="button"], input, select, textarea {
    transition: var(--sf-widget-transition, background-color 0.28s ease, background 0.28s ease, color 0.28s ease, border-color 0.28s ease, opacity 0.28s ease);
    font-family: inherit;
  }
  .sf-card {
    background: var(--sf-widget-card-bg);
    border: var(--sf-widget-card-border);
    box-shadow: var(--sf-widget-card-shadow);
    border-radius: var(--sf-widget-card-radius);
    backdrop-filter: var(--sf-backdrop-blur, none);
    -webkit-backdrop-filter: var(--sf-backdrop-blur, none);
  }
  .sf-input, .sf-select {
    background: var(--sf-widget-control-bg);
    border: 1px solid var(--sf-widget-control-border);
    border-radius: var(--sf-widget-control-radius);
    color: var(--sf-text-primary);
    outline: none;
  }
  .sf-btn {
    background: var(--sf-widget-btn-bg);
    border: 1px solid var(--sf-widget-btn-border);
    border-radius: var(--sf-widget-control-radius);
    color: var(--sf-widget-btn-text);
    cursor: pointer;
  }
  .sf-btn:hover:not(:disabled) {
    background: var(--sf-widget-btn-hover-bg);
  }
  .sf-btn-primary {
    background: var(--accent-color, #fbbf24);
    border: 1px solid transparent;
    border-radius: var(--sf-widget-control-radius);
    color: var(--sf-text-on-accent, #000000);
    font-weight: 700;
    cursor: pointer;
  }
  .sf-badge {
    background: var(--sf-pill-bg);
    border: 1px solid var(--sf-pill-border);
    color: var(--sf-pill-text);
    border-radius: var(--sf-radius-xs, 4px);
  }
  *::-webkit-scrollbar { width: 2.5px !important; height: 2.5px !important; }
  *::-webkit-scrollbar-track { background: transparent !important; }
  *::-webkit-scrollbar-thumb { background: var(--sf-scrollbar-thumb, rgba(255, 255, 255, 0.16)) !important; border-radius: var(--sf-radius-xs, 0px) !important; }
  *::-webkit-scrollbar-thumb:hover { background: var(--sf-scrollbar-thumb-hover, rgba(255, 255, 255, 0.32)) !important; }
</style>
<script>
(function() {
  var _seq = 1;
  var _pending = {};
  var _visListeners = [];
  var _eventListeners = {};
  window.__SFP_MOUNT_SLOT__ = ${slotJson};

  window.addEventListener("message", function(ev) {
    if (ev.source !== window.parent) return;
    var d = ev.data;
    if (!d) return;
    if (d.__sfp_visualizer) {
      for (var i = 0; i < _visListeners.length; i++) {
        try { _visListeners[i](d.frame); } catch (e) {}
      }
      return;
    }
    if (d.__sfp_event && d.name) {
      var list = _eventListeners[d.name] || [];
      for (var j = 0; j < list.length; j++) {
        try { list[j](d.data); } catch (e) {}
      }
      return;
    }
    if (d.__sfp_theme) {
      if (d.accent) document.documentElement.style.setProperty("--accent-color", d.accent);
      if (d.accentRgb) document.documentElement.style.setProperty("--accent-color-rgb", d.accentRgb);
      if (d.colorScheme) document.documentElement.style.colorScheme = d.colorScheme;
      if (d.vars && typeof d.vars === "object") {
        Object.keys(d.vars).forEach(function(k) {
          document.documentElement.style.setProperty(k, d.vars[k]);
        });
      }
      return;
    }
    if (!d.__sfp_res) return;
    var entry = _pending[d.id];
    if (!entry) return;
    delete _pending[d.id];
    if (d.ok) entry.resolve(d.data);
    else entry.reject(new Error(d.error || "Plugin call failed"));
  });

  function sendPost(kind, payload) {
    window.parent.postMessage({ __sfp_req: true, kind: kind, payload: payload }, "*");
  }

  window.SonicFlamePlugin = {
    mountSlot: ${slotJson},
    call: function(action, payload) {
      var id = _seq++;
      return new Promise(function(resolve, reject) {
        _pending[id] = { resolve: resolve, reject: reject };
        window.parent.postMessage({
          __sfp_req: true,
          kind: "call",
          id: id,
          action: action,
          payload: payload === undefined ? {} : payload
        }, "*");
      });
    },
    visualizer: {
      onFrame: function(cb) {
        if (typeof cb === "function") _visListeners.push(cb);
        return function() {
          _visListeners = _visListeners.filter(function(f) { return f !== cb; });
        };
      }
    },
    events: {
      emit: function(name, data) {
        sendPost("plugin_event", { name: name, data: data });
      },
      on: function(name, cb) {
        if (typeof cb !== "function") return function() {};
        if (!_eventListeners[name]) _eventListeners[name] = [];
        _eventListeners[name].push(cb);
        return function() {
          _eventListeners[name] = (_eventListeners[name] || []).filter(function(f) { return f !== cb; });
        };
      }
    },
    player: {
      playTrack: function(track) { sendPost("player_play_track", track); },
      playArtist: function(artist) { sendPost("player_play_artist", { artist: artist }); },
      playGenre: function(genre) { sendPost("player_play_genre", { genre: genre }); },
      openFolder: function(folderPath, folderName) {
        sendPost("player_open_folder", { folderPath: folderPath, folderName: folderName });
      },
      getCurrentTrack: function() {
        var id = _seq++;
        return new Promise(function(resolve, reject) {
          _pending[id] = { resolve: resolve, reject: reject };
          window.parent.postMessage({
            __sfp_req: true,
            kind: "player_get_current_track",
            id: id,
            payload: {}
          }, "*");
        });
      }
    },
    host: {
      showInFolder: function(filepath) { sendPost("show_in_folder", { filepath: filepath }); },
      openExternalUrl: function(url) { sendPost("open_external_url", { url: url }); },
      pickLibraryFolder: function(opts) {
        var id = _seq++;
        return new Promise(function(resolve, reject) {
          _pending[id] = { resolve: resolve, reject: reject };
          window.parent.postMessage({
            __sfp_req: true,
            kind: "pick_library_folder",
            id: id,
            payload: opts === undefined ? {} : opts
          }, "*");
        });
      },
      close: function() { sendPost("close_window", {}); }
    }
  };
})();
</script>`;

  if (/<\/head>/i.test(rawHtml)) {
    return rawHtml.replace(/<\/head>/i, `${sdkInject}\n</head>`);
  }
  if (/<head(\s[^>]*)?>/i.test(rawHtml)) {
    return rawHtml.replace(/<head(\s[^>]*)?>/i, (m) => `${m}\n${sdkInject}`);
  }
  if (/<body(\s[^>]*)?>/i.test(rawHtml)) {
    return rawHtml.replace(/<body(\s[^>]*)?>/i, (m) => `${m}\n${sdkInject}`);
  }
  return `<!DOCTYPE html><html><head>${sdkInject}</head><body>${rawHtml}</body></html>`;
}
