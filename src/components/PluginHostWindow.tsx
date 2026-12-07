import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { WindowCloseIcon, YandexMusicIcon } from "../assets/icons";
import { FolderBrowserModal } from "./FolderBrowserModal";
import {
  PluginUiBundleDto,
  VisualizerFrameDto,
  invokeCallPluginAction,
  invokeGetCurrentPlayingTrackInfo,
  invokeGetPluginUiBundle,
  invokeOpenExternalUrl,
  invokeShowInFolder,
  invokeStopPluginPreview,
} from "../utils/audioBridge";
import {
  buildInjectedPluginHtml,
  readCurrentThemeSnapshot,
} from "../utils/pluginHtmlBridge";
import "./PluginHostWindow.css";

interface PluginHostWindowProps {
  pluginName: string;
  onClose: () => void;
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
      } else if (msg.kind === "plugin_event" && msg.payload?.name) {
        emit("plugin-custom-event", {
          pluginName,
          name: String(msg.payload.name),
          data: msg.payload.data,
        }).catch(() => {});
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
    const snap = readCurrentThemeSnapshot();
    iframeRef.current?.contentWindow?.postMessage(
      { __sfp_theme: true, ...snap },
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

  useEffect(() => {
    if (!bundle?.permissions?.includes("audio:visualizer")) return;
    let active = true;
    let unlistenVis: (() => void) | undefined;
    listen<VisualizerFrameDto>("visualizer-frame", (event) => {
      if (!active) return;
      iframeRef.current?.contentWindow?.postMessage(
        { __sfp_visualizer: true, frame: event.payload },
        "*"
      );
    }).then((fn) => {
      if (!active) fn();
      else unlistenVis = fn;
    });
    return () => {
      active = false;
      if (unlistenVis) unlistenVis();
    };
  }, [bundle]);

  const wrappedHtml = useMemo(() => {
    if (!bundle?.ui_html) return "";
    return buildInjectedPluginHtml(bundle.ui_html, readCurrentThemeSnapshot(), null);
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
