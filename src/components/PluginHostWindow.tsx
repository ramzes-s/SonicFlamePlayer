import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { WindowCloseIcon, YandexMusicIcon } from "../assets/icons";
import { FolderBrowserModal } from "./FolderBrowserModal";
import {
  PluginUiBundleDto,
  invokeCallPluginAction,
  invokeGetCurrentPlayingTrackInfo,
  invokeGetPluginUiBundle,
  invokeOpenExternalUrl,
  invokeShowInFolder,
  invokeStopPluginPreview,
} from "../utils/audioBridge";
import "./PluginHostWindow.css";

interface PluginHostWindowProps {
  pluginName: string;
  onClose: () => void;
}

const THEME_VAR_NAMES = [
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

function collectThemeVars(): Record<string, string> {
  const style = getComputedStyle(document.documentElement);
  const vars: Record<string, string> = {};
  for (const name of THEME_VAR_NAMES) {
    const val = style.getPropertyValue(name).trim();
    if (val) vars[name] = val;
  }
  return vars;
}

function buildInjectedPluginHtml(
  rawHtml: string,
  accent: string,
  accentRgb: string,
  colorScheme: string,
  themeVars: Record<string, string>
): string {
  const varsCss = Object.entries(themeVars)
    .map(([k, v]) => `    ${k}: ${v};`)
    .join("\n");
  const sdkInject = `
<style>
  :root {
    color-scheme: ${colorScheme};
    --accent-color: ${accent};
    --accent-color-rgb: ${accentRgb};
${varsCss}
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: 100%;
    height: 100%;
    background: var(--sf-widget-bg, transparent) !important;
    color: var(--sf-text-primary, #f4f4f5);
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    user-select: none;
    -webkit-user-select: none;
  }
  button, a, [role="button"], input, select, textarea {
    transition: var(--sf-widget-transition, background-color 0.28s ease, background 0.28s ease, color 0.28s ease, border-color 0.28s ease, opacity 0.28s ease);
    font-family: inherit;
  }
  /* Standardized Widget Elements */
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
  window.addEventListener("message", function(ev) {
    var d = ev.data;
    if (!d) return;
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

  if (rawHtml.includes("</head>")) {
    return rawHtml.replace("</head>", `${sdkInject}\n</head>`);
  }
  return `${sdkInject}\n${rawHtml}`;
}

export const PluginHostWindow: React.FC<PluginHostWindowProps> = ({ pluginName, onClose }) => {
  const [bundle, setBundle] = useState<PluginUiBundleDto | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [loading, setLoading] = useState<boolean>(true);
  const [folderPickReq, setFolderPickReq] = useState<{ id: number; title?: string; initialFolderPath?: string } | null>(null);
  const folderResolvedRef = useRef<boolean>(false);
  const iframeRef = useRef<HTMLIFrameElement | null>(null);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setErrorMsg(null);
    if (!pluginName) {
      setErrorMsg("Не указан идентификатор плагина");
      setLoading(false);
      return;
    }

    invokeGetPluginUiBundle(pluginName)
      .then((res) => {
        if (active) setBundle(res);
      })
      .catch((err) => {
        if (active) setErrorMsg(String(err));
      })
      .finally(() => {
        if (active) setLoading(false);
      });

    return () => {
      active = false;
    };
  }, [pluginName]);

  useEffect(() => {
    const onMessage = async (ev: MessageEvent) => {
      if (!iframeRef.current || ev.source !== iframeRef.current.contentWindow) return;
      const msg = ev.data;
      if (!msg || !msg.__sfp_req) return;

      const perms = new Set(bundle?.permissions || []);

      if (msg.kind === "call") {
        try {
          const payloadStr =
            typeof msg.payload === "string" ? msg.payload : JSON.stringify(msg.payload ?? {});
          const rawResp = await invokeCallPluginAction(pluginName, String(msg.action || ""), payloadStr);
          let parsed: any = rawResp;
          try {
            parsed = JSON.parse(rawResp);
          } catch {}
          iframeRef.current?.contentWindow?.postMessage(
            { __sfp_res: true, id: msg.id, ok: true, data: parsed },
            "*"
          );
        } catch (err) {
          iframeRef.current?.contentWindow?.postMessage(
            { __sfp_res: true, id: msg.id, ok: false, error: String(err) },
            "*"
          );
        }
      } else if (msg.kind === "player_play_track") {
        if (perms.has("player:play") && msg.payload?.filepath) {
          emit("library-play-track", msg.payload).catch(() => {});
        }
      } else if (msg.kind === "player_play_artist") {
        if (perms.has("player:play") && msg.payload?.artist) {
          emit("library-play-artist", { artist: msg.payload.artist }).catch(() => {});
        }
      } else if (msg.kind === "player_play_genre") {
        if (perms.has("player:play") && msg.payload?.genre) {
          emit("library-play-genre", { genre: msg.payload.genre }).catch(() => {});
        }
      } else if (msg.kind === "player_open_folder") {
        if (perms.has("player:play") && msg.payload?.folderPath) {
          emit("select-folder", {
            folderPath: String(msg.payload.folderPath),
            folderName: String(msg.payload.folderName || ""),
          }).catch(() => {});
        }
      } else if (msg.kind === "player_get_current_track") {
        try {
          const info = await invokeGetCurrentPlayingTrackInfo();
          iframeRef.current?.contentWindow?.postMessage(
            { __sfp_res: true, id: msg.id, ok: true, data: info || null },
            "*"
          );
        } catch (err) {
          iframeRef.current?.contentWindow?.postMessage(
            { __sfp_res: true, id: msg.id, ok: false, error: String(err) },
            "*"
          );
        }
      } else if (msg.kind === "show_in_folder") {
        if (perms.has("fs:reveal") && msg.payload?.filepath) {
          invokeShowInFolder(msg.payload.filepath).catch(() => {});
        }
      } else if (msg.kind === "open_external_url") {
        if ((perms.has("net:http") || perms.has("net:open_external")) && msg.payload?.url) {
          invokeOpenExternalUrl(String(msg.payload.url)).catch(() => {});
        }
      } else if (msg.kind === "pick_library_folder") {
        if (!perms.has("fs:write_library") && !perms.has("db:read")) {
          iframeRef.current?.contentWindow?.postMessage(
            { __sfp_res: true, id: msg.id, ok: false, error: "Permission denied: fs:write_library" },
            "*"
          );
          return;
        }
        folderResolvedRef.current = false;
        setFolderPickReq({
          id: msg.id,
          title: msg.payload?.title,
          initialFolderPath: msg.payload?.initialFolderPath,
        });
      } else if (msg.kind === "close_window") {
        if (perms.has("player:play")) {
          invokeStopPluginPreview().catch(() => {});
        }
        onClose();
      }
    };

    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
      if (bundle?.permissions?.includes("player:play")) {
        invokeStopPluginPreview().catch(() => {});
      }
    };
  }, [bundle, pluginName, onClose]);

  const syncIframeTheme = useCallback(() => {
    const style = getComputedStyle(document.documentElement);
    const accent = style.getPropertyValue("--accent-color").trim() || "#fbbf24";
    const accentRgb = style.getPropertyValue("--accent-color-rgb").trim() || "251, 191, 36";
    const colorScheme = style.colorScheme === "light" ? "light" : "dark";
    const vars = collectThemeVars();
    iframeRef.current?.contentWindow?.postMessage(
      { __sfp_theme: true, accent, accentRgb, colorScheme, vars },
      "*"
    );
  }, []);

  useEffect(() => {
    const observer = new MutationObserver(() => {
      syncIframeTheme();
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["style", "data-theme"],
    });

    let unlistenAccent: (() => void) | undefined;
    let unlistenTheme: (() => void) | undefined;
    listen("accent-color-changed", () => {
      requestAnimationFrame(syncIframeTheme);
    }).then((fn) => {
      unlistenAccent = fn;
    });
    listen("theme-changed", () => {
      requestAnimationFrame(syncIframeTheme);
    }).then((fn) => {
      unlistenTheme = fn;
    });

    syncIframeTheme();

    return () => {
      observer.disconnect();
      if (unlistenAccent) unlistenAccent();
      if (unlistenTheme) unlistenTheme();
    };
  }, [syncIframeTheme]);

  const wrappedHtml = useMemo(() => {
    if (!bundle?.ui_html) return "";
    const style = getComputedStyle(document.documentElement);
    const accent = style.getPropertyValue("--accent-color").trim() || "#fbbf24";
    const accentRgb = style.getPropertyValue("--accent-color-rgb").trim() || "251, 191, 36";
    const colorScheme = style.colorScheme === "light" ? "light" : "dark";
    const vars = collectThemeVars();
    return buildInjectedPluginHtml(bundle.ui_html, accent, accentRgb, colorScheme, vars);
  }, [bundle]);

  return (
    <div className={folderPickReq ? "plugin-host-window picking-folder" : "plugin-host-window"}>
      <div className="plugin-host-titlebar" data-tauri-drag-region>
        <div className="plugin-host-titlebar-left" data-tauri-drag-region>
          {pluginName === "ym_downloader" && (
            <YandexMusicIcon size={16} color="var(--accent-color, #fbbf24)" />
          )}
          <span className="plugin-host-title">{bundle?.display_name || pluginName}</span>
          <span className="plugin-host-meta">plugin: {pluginName}</span>
        </div>
        <div className="plugin-host-titlebar-actions" data-tauri-drag-region="false">
          <button
            type="button"
            className="window-btn close"
            onClick={onClose}
            title="Закрыть"
            aria-label="Закрыть"
          >
            <WindowCloseIcon size={12} />
          </button>
        </div>
      </div>

      <div className="plugin-host-body">
        {loading && <div className="plugin-host-status">Загрузка защищённого модуля плагина...</div>}
        {errorMsg && (
          <div className="plugin-host-error">
            <div>Не удалось открыть плагин:</div>
            <code>{errorMsg}</code>
          </div>
        )}
        {!loading && !errorMsg && bundle && (
          <iframe
            ref={iframeRef}
            className="plugin-host-iframe"
            title={bundle.display_name}
            sandbox="allow-scripts"
            srcDoc={wrappedHtml}
            onLoad={syncIframeTheme}
          />
        )}
      </div>

      {folderPickReq && (
        <FolderBrowserModal
          isOpen={true}
          title={folderPickReq.title || "Выберите папку для сохранения"}
          confirmButtonText="Выбрать папку"
          showCancelButton={false}
          initialFolderPath={folderPickReq.initialFolderPath}
          onSelectFolder={(folderPath) => {
            folderResolvedRef.current = true;
            iframeRef.current?.contentWindow?.postMessage(
              { __sfp_res: true, id: folderPickReq.id, ok: true, data: folderPath },
              "*"
            );
            setFolderPickReq(null);
          }}
          onClose={() => {
            if (!folderResolvedRef.current) {
              iframeRef.current?.contentWindow?.postMessage(
                { __sfp_res: true, id: folderPickReq.id, ok: true, data: null },
                "*"
              );
            }
            setFolderPickReq(null);
          }}
        />
      )}
    </div>
  );
};
