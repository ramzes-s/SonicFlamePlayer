import React, { useState, useEffect, useRef } from "react";
import App from "./App";
import { SettingsModal } from "./components/SettingsModal";
import { EqualizerModal } from "./components/EqualizerModal";
import { TagEditorModal } from "./components/TagEditorModal";
import { FolderBrowserModal } from "./components/FolderBrowserModal";
import { PlaylistsModal } from "./components/PlaylistsModal";
import { FlacDownloaderModal } from "./components/FlacDownloaderModal";
import { YmDownloaderModal } from "./components/YmDownloaderModal";
import { LibraryModal } from "./components/LibraryModal";
import { PluginHostWindow } from "./components/PluginHostWindow";
import { OnlineCoverSearchWindow } from "./components/OnlineCoverSearchWindow";
import { OnlineTrackSearchWindow } from "./components/OnlineTrackSearchWindow";
import { MoveTrackWindow } from "./components/MoveTrackWindow";
import { MiniPlayerWidget } from "./components/MiniPlayerWidget";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  invokeGetAllSettings,
  invokeGetCurrentPlayingTrackInfo,
  invokeSaveSetting,
  invokeSetEqualizerGains,
  invokeSetEqualizerEnabled,
  invokeOpenSubwindow,
} from "./utils/audioBridge";
import { AccentSoftenMode, normalizeSoftenMode, softenAccentColor } from "./utils/colorExtractor";
import { applyThemeToDocument, computeContrastTextForHex } from "./themes/registry";

export function applyAccentColor(hex: string) {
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

// Helper to close native subwindow via Tauri API
const closeCurrentSubwindow = async () => {
  try {
    const win = getCurrentWindow();
    // Allow any pending IPC events to flush before closing the webview
    await new Promise((r) => setTimeout(r, 60));
    try {
      await win.close();
    } catch {
      await win.destroy();
    }
  } catch (err) {
    try {
      window.close();
    } catch {
      // ignore
    }
  }
};

// Standalone Equalizer View
const StandaloneEqualizer: React.FC = () => {
  const [gains, setGains] = useState<number[]>([0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
  const [isEnabled, setIsEnabled] = useState(true);
  const [isAutoGenre, setIsAutoGenre] = useState(true);
  const [currentGenre, setCurrentGenre] = useState<string>("");

  useEffect(() => {
    invokeGetAllSettings().then((all) => {
      if (all.eq_gains) {
        try {
          const parsed = JSON.parse(all.eq_gains);
          if (Array.isArray(parsed) && parsed.length === 10) setGains(parsed);
        } catch {}
      }
      if (all.eq_enabled !== undefined) {
        setIsEnabled(all.eq_enabled === "true" || all.eq_enabled === "1");
      }
      if (all.eq_auto_genre !== undefined) {
        setIsAutoGenre(all.eq_auto_genre === "true" || all.eq_auto_genre === "1");
      }
    });

    invokeGetCurrentPlayingTrackInfo()
      .then((info) => {
        if (info?.genre && typeof info.genre === "string") {
          const primary =
            info.genre
              .split(/[;:/,\0]+/)
              .map((s: string) => s.trim())
              .find(Boolean) || "";
          setCurrentGenre(primary);
        }
      })
      .catch(() => {});

    let unlistenGains: (() => void) | undefined;
    let unlistenEnabled: (() => void) | undefined;
    let unlistenAutoGenre: (() => void) | undefined;
    let unlistenGenre: (() => void) | undefined;

    listen<{ gains: number[] }>("equalizer-gains-changed", (e) => {
      if (Array.isArray(e.payload?.gains) && e.payload.gains.length === 10) {
        setGains(e.payload.gains);
      }
    }).then((fn) => { unlistenGains = fn; });

    listen<{ enabled: boolean }>("equalizer-enabled-changed", (e) => {
      if (e.payload?.enabled !== undefined) {
        setIsEnabled(e.payload.enabled);
      }
    }).then((fn) => { unlistenEnabled = fn; });

    listen<{ autoGenre: boolean }>("equalizer-auto-genre-changed", (e) => {
      if (e.payload?.autoGenre !== undefined) {
        setIsAutoGenre(e.payload.autoGenre);
      }
    }).then((fn) => { unlistenAutoGenre = fn; });

    listen<{ genre?: string }>("active-track-genre-changed", (e) => {
      if (typeof e.payload?.genre === "string") {
        setCurrentGenre(e.payload.genre);
      }
    }).then((fn) => { unlistenGenre = fn; });

    return () => {
      if (unlistenGains) unlistenGains();
      if (unlistenEnabled) unlistenEnabled();
      if (unlistenAutoGenre) unlistenAutoGenre();
      if (unlistenGenre) unlistenGenre();
    };
  }, []);

  const handleGainsChange = async (newGains: number[]) => {
    setGains(newGains);
    await invokeSetEqualizerGains(newGains);
    await invokeSaveSetting("eq_gains", JSON.stringify(newGains));
    await emit("equalizer-gains-changed", { gains: newGains }).catch(() => {});
  };

  const handleToggleEnabled = async (enabled: boolean) => {
    setIsEnabled(enabled);
    await invokeSetEqualizerEnabled(enabled);
    await invokeSaveSetting("eq_enabled", String(enabled));
    await emit("equalizer-enabled-changed", { enabled }).catch(() => {});
  };

  const handleToggleAutoGenre = async (enabled: boolean) => {
    setIsAutoGenre(enabled);
    await invokeSaveSetting("eq_auto_genre", String(enabled));
    await emit("equalizer-auto-genre-changed", { autoGenre: enabled }).catch(() => {});
  };

  return (
    <div className="standalone-window">
      <EqualizerModal
        isOpen={true}
        onClose={closeCurrentSubwindow}
        gains={gains}
        onGainsChange={handleGainsChange}
        isEnabled={isEnabled}
        onToggleEnabled={handleToggleEnabled}
        isAutoGenre={isAutoGenre}
        currentGenre={currentGenre}
        onToggleAutoGenre={handleToggleAutoGenre}
      />
    </div>
  );
};

// Standalone Settings View
const StandaloneSettings: React.FC = () => {
  const [accentColor, setAccentColor] = useState("#fbbf24");
  const [dynamicColorEnabled, setDynamicColorEnabled] = useState(true);
  const [softenAccentMode, setSoftenAccentMode] = useState<AccentSoftenMode>("off");
  const [playlistDisplayMode, setPlaylistDisplayMode] = useState<"artist_top" | "title_top">("artist_top");
  const [showBitrateBadge, setShowBitrateBadge] = useState(true);

  useEffect(() => {
    invokeGetAllSettings().then((all) => {
      const soften = normalizeSoftenMode(all.soften_accent_color);
      setSoftenAccentMode(soften);
      if (all.accent_color) {
        setAccentColor(all.accent_color);
      }
      const active = all.active_accent_color || all.accent_color;
      if (active) {
        applyAccentColor(softenAccentColor(active, soften));
      }
      const dynRaw = all.dynamic_accent_color ?? all.dynamic_color;
      if (dynRaw !== undefined) {
        setDynamicColorEnabled(dynRaw === "true" || dynRaw === "1");
      }
      if (all.playlist_display_mode === "title_top" || all.playlist_display_mode === "artist_top") {
        setPlaylistDisplayMode(all.playlist_display_mode);
      }
      if (all.show_bitrate_badge !== undefined) {
        setShowBitrateBadge(all.show_bitrate_badge === "true" || all.show_bitrate_badge === "1");
      }
    });

    let unlisten: (() => void) | undefined;
    listen<{ accentColor: string }>("accent-color-changed", (e) => {
      if (e.payload?.accentColor) {
        applyAccentColor(e.payload.accentColor);
      }
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const handleAccentColorChange = async (color: string) => {
    setAccentColor(color);
    applyAccentColor(softenAccentColor(color, softenAccentMode));
    await invokeSaveSetting("accent_color", color);
    try {
      await emit("settings-changed", { key: "accent_color", value: color });
    } catch {}
  };

  const handleToggleDynamicColor = async (enabled: boolean) => {
    setDynamicColorEnabled(enabled);
    await invokeSaveSetting("dynamic_accent_color", String(enabled));
    try {
      await emit("settings-changed", { key: "dynamic_accent_color", value: String(enabled) });
    } catch {}
  };

  const handleChangeSoftenAccentMode = async (mode: AccentSoftenMode) => {
    setSoftenAccentMode(mode);
    await invokeSaveSetting("soften_accent_color", mode);
    if (!dynamicColorEnabled) {
      applyAccentColor(softenAccentColor(accentColor, mode));
    }
    try {
      await emit("settings-changed", { key: "soften_accent_color", value: mode });
    } catch {}
  };

  const handleChangePlaylistDisplayMode = async (mode: "artist_top" | "title_top") => {
    setPlaylistDisplayMode(mode);
    await invokeSaveSetting("playlist_display_mode", mode);
    try {
      await emit("settings-changed", { key: "playlist_display_mode", value: mode });
    } catch {}
  };

  const handleToggleShowBitrateBadge = async (show: boolean) => {
    setShowBitrateBadge(show);
    await invokeSaveSetting("show_bitrate_badge", String(show));
    try {
      await emit("settings-changed", { key: "show_bitrate_badge", value: String(show) });
    } catch {}
  };

  return (
    <div className="standalone-window">
      <SettingsModal
        isOpen={true}
        onClose={closeCurrentSubwindow}
        accentColor={accentColor}
        onAccentColorChange={handleAccentColorChange}
        dynamicColorEnabled={dynamicColorEnabled}
        onToggleDynamicColor={handleToggleDynamicColor}
        softenAccentMode={softenAccentMode}
        onChangeSoftenAccentMode={handleChangeSoftenAccentMode}
        onOpenFolderScanner={() => {
          emit("request-first-launch-scanner").catch(() => {});
          closeCurrentSubwindow();
        }}
        playlistDisplayMode={playlistDisplayMode}
        onChangePlaylistDisplayMode={handleChangePlaylistDisplayMode}
        showBitrateBadge={showBitrateBadge}
        onToggleShowBitrateBadge={handleToggleShowBitrateBadge}
      />
    </div>
  );
};

// Standalone Tag Editor View
const StandaloneTagEditor: React.FC<{ filePath: string }> = ({ filePath: initialFilePath }) => {
  const [currentFilePath, setCurrentFilePath] = useState<string>(initialFilePath);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<{ filePath: string }>("tag-editor-change-file", (e) => {
      if (e.payload?.filePath) {
        setCurrentFilePath(e.payload.filePath);
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const handleSaved = async (updatedTags?: any) => {
    try {
      await emit("tracks-updated", {
        filePath: updatedTags?.filepath || currentFilePath,
        updatedTags,
      });
    } catch {}
  };

  const handleDeleted = async () => {
    try {
      await emit("track-deleted", { filePath: currentFilePath });
    } catch {}
    closeCurrentSubwindow();
  };

  const handleMoved = async (oldPath: string, newPath: string) => {
    try {
      await emit("track-moved", { oldPath, newPath });
    } catch {}
    setCurrentFilePath(newPath);
  };

  return (
    <div className="standalone-window">
      <TagEditorModal
        key={currentFilePath}
        isOpen={true}
        filePath={currentFilePath}
        onClose={closeCurrentSubwindow}
        onSaved={handleSaved}
        onDeleted={handleDeleted}
        onMoved={handleMoved}
      />
    </div>
  );
};

// Standalone Folder Browser View
const StandaloneFolderBrowser: React.FC<{ initialFolder?: string | null }> = ({ initialFolder }) => {
  const handleSelectFolder = async (folderPath: string, folderName: string) => {
    try {
      await emit("select-folder", { folderPath, folderName });
      await new Promise((r) => setTimeout(r, 60));
    } catch (e) {
      console.warn("Failed to emit select-folder event:", e);
    }
  };

  return (
    <div className="standalone-window folder-browser-window">
      <FolderBrowserModal
        isOpen={true}
        onClose={closeCurrentSubwindow}
        onSelectFolder={handleSelectFolder}
        initialFolderPath={initialFolder || undefined}
      />
    </div>
  );
};

// Standalone Playlists View
const StandalonePlaylists: React.FC<{ track?: string | null }> = ({ track }) => {
  const handleSelectPlaylist = async (kind: string, name: string) => {
    try {
      await emit("select-playlist", { kind, name });
      await new Promise((r) => setTimeout(r, 60));
    } catch (e) {
      console.warn("Failed to emit select-playlist event:", e);
    }
  };

  return (
    <div className="standalone-window">
      <PlaylistsModal
        isOpen={true}
        trackToAddToPlaylist={track}
        onClose={closeCurrentSubwindow}
        onSelectPlaylist={handleSelectPlaylist}
      />
    </div>
  );
};

// Standalone FLAC Downloader View
const StandaloneFlacDownloader: React.FC = () => {
  return (
    <div className="standalone-window">
      <FlacDownloaderModal
        isOpen={true}
        onClose={closeCurrentSubwindow}
      />
    </div>
  );
};

// Standalone Yandex Music Downloader View
const StandaloneYmDownloader: React.FC = () => {
  return (
    <div className="standalone-window">
      <YmDownloaderModal
        isOpen={true}
        onClose={closeCurrentSubwindow}
      />
    </div>
  );
};

// Standalone Library View
const StandaloneLibrary: React.FC = () => {
  const handleOpenTagEditor = async (filePath: string) => {
    try {
      await emit("tag-editor-change-file", { filePath });
    } catch {}
    invokeOpenSubwindow(
      "tag-editor-window",
      "Редактор тегов",
      `index.html?window=tag-editor&filepath=${encodeURIComponent(filePath)}`,
      820,
      660
    );
  };

  return (
    <div className="standalone-window">
      <LibraryModal
        isOpen={true}
        onClose={closeCurrentSubwindow}
        onEditTags={handleOpenTagEditor}
      />
    </div>
  );
};

// Universal Dynamic Plugin Host View
const StandalonePluginHost: React.FC<{ pluginName: string }> = ({ pluginName }) => {
  return (
    <div className="standalone-window">
      <PluginHostWindow pluginName={pluginName} onClose={closeCurrentSubwindow} />
    </div>
  );
};

// Root Router Component
class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { hasError: boolean; error: Error | null }
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false, error: null };
  }
  static getDerivedStateFromError(error: Error) {
    return { hasError: true, error };
  }
  componentDidCatch(error: Error, info: any) {
    console.error("WindowRouter ErrorBoundary caught:", error, info);
  }
  render() {
    if (this.state.hasError) {
      return (
        <div style={{ color: "#ff6b6b", padding: 24, background: "#111", height: "100vh", fontFamily: "sans-serif" }}>
          <h2 style={{ fontSize: 18, marginBottom: 12 }}>Ошибка загрузки окна</h2>
          <pre style={{ whiteSpace: "pre-wrap", color: "#ccc", fontSize: 13, background: "#1a1a1a", padding: 12 }}>
            {this.state.error?.stack || this.state.error?.message || String(this.state.error)}
          </pre>
          <button
            onClick={() => closeCurrentSubwindow()}
            style={{ marginTop: 16, padding: "8px 16px", background: "#333", color: "#fff", border: "none", cursor: "pointer" }}
          >
            Закрыть окно
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

export const WindowRouter: React.FC = () => {
  const [routeInfo, setRouteInfo] = useState<{
    windowType: string | null;
    filePath: string | null;
    trackParam: string | null;
    folderParam: string | null;
    queryParam: string | null;
    artistParam: string | null;
    titleParam: string | null;
    albumParam: string | null;
    durationParam: string | null;
    pluginParam: string | null;
  }>(() => {
    const g = window as any;
    const raw = g.__SUBWINDOW_QUERY__ || window.location.search || window.location.hash || "";
    let windowType: string | null = null;
    let filePath: string | null = null;
    let trackParam: string | null = null;
    let folderParam: string | null = null;
    let queryParam: string | null = null;
    let artistParam: string | null = null;
    let titleParam: string | null = null;
    let albumParam: string | null = null;
    let durationParam: string | null = null;
    let pluginParam: string | null = null;

    if (raw) {
      const qIndex = raw.indexOf("?");
      const hIndex = raw.indexOf("#");
      const searchPart = qIndex !== -1 ? raw.slice(qIndex) : (hIndex !== -1 ? "?" + raw.slice(hIndex + 1) : raw);
      try {
        const sp = new URLSearchParams(searchPart);
        windowType = sp.get("window");
        filePath = sp.get("filepath");
        trackParam = sp.get("track");
        folderParam = sp.get("folder");
        queryParam = sp.get("query");
        artistParam = sp.get("artist");
        titleParam = sp.get("title");
        albumParam = sp.get("album");
        durationParam = sp.get("duration");
        pluginParam = sp.get("plugin");
        const acc = sp.get("accent");
        if (acc) {
          applyAccentColor(acc);
        }
      } catch {}
    }

    if (!windowType) {
      const label = g.__SUBWINDOW_LABEL__ || "";
      if (label.includes("mini-widget")) windowType = "mini-widget";
      else if (label.includes("settings")) windowType = "settings";
      else if (label.includes("equalizer")) windowType = "equalizer";
      else if (label.includes("folder-browser")) windowType = "folder-browser";
      else if (label.includes("playlists")) windowType = "playlists";
      else if (label.includes("cover-search")) windowType = "cover-search";
      else if (label.includes("track-search")) windowType = "track-search";
      else if (label.includes("move-folder")) windowType = "move-folder";
      else if (label.includes("tageditor") || label.includes("tag-editor")) windowType = "tag-editor";
      else if (label.includes("flac-downloader")) windowType = "flac-downloader";
      else if (label.includes("ym-downloader")) windowType = "ym-downloader";
      else if (label.startsWith("plugin-host-")) {
        windowType = "plugin-host";
        pluginParam = label.slice("plugin-host-".length);
      }
      else if (label.includes("library")) windowType = "library";
    }

    return {
      windowType,
      filePath,
      trackParam,
      folderParam,
      queryParam,
      artistParam,
      titleParam,
      albumParam,
      durationParam,
      pluginParam,
    };
  });

  // Re-check on mount in case script injection timing was slightly after initial state eval
  useEffect(() => {
    const g = window as any;
    const raw = g.__SUBWINDOW_QUERY__ || window.location.search || window.location.hash || "";
    let windowType: string | null = null;
    let filePath: string | null = null;
    let trackParam: string | null = null;
    let folderParam: string | null = null;
    let queryParam: string | null = null;
    let artistParam: string | null = null;
    let titleParam: string | null = null;
    let albumParam: string | null = null;
    let durationParam: string | null = null;
    let pluginParam: string | null = null;

    if (raw) {
      const qIndex = raw.indexOf("?");
      const hIndex = raw.indexOf("#");
      const searchPart = qIndex !== -1 ? raw.slice(qIndex) : (hIndex !== -1 ? "?" + raw.slice(hIndex + 1) : raw);
      try {
        const sp = new URLSearchParams(searchPart);
        windowType = sp.get("window");
        filePath = sp.get("filepath");
        trackParam = sp.get("track");
        folderParam = sp.get("folder");
        queryParam = sp.get("query");
        artistParam = sp.get("artist");
        titleParam = sp.get("title");
        albumParam = sp.get("album");
        durationParam = sp.get("duration");
        pluginParam = sp.get("plugin");
        const acc = sp.get("accent");
        if (acc) {
          applyAccentColor(acc);
        }
      } catch {}
    }

    if (!windowType) {
      const label = g.__SUBWINDOW_LABEL__ || "";
      if (label.includes("mini-widget")) windowType = "mini-widget";
      else if (label.includes("settings")) windowType = "settings";
      else if (label.includes("equalizer")) windowType = "equalizer";
      else if (label.includes("folder-browser")) windowType = "folder-browser";
      else if (label.includes("playlists")) windowType = "playlists";
      else if (label.includes("cover-search")) windowType = "cover-search";
      else if (label.includes("track-search")) windowType = "track-search";
      else if (label.includes("move-folder")) windowType = "move-folder";
      else if (label.includes("tageditor") || label.includes("tag-editor")) windowType = "tag-editor";
      else if (label.includes("flac-downloader")) windowType = "flac-downloader";
      else if (label.includes("ym-downloader")) windowType = "ym-downloader";
      else if (label.startsWith("plugin-host-")) {
        windowType = "plugin-host";
        pluginParam = label.slice("plugin-host-".length);
      }
      else if (label.includes("library")) windowType = "library";
    }

    if (
      windowType !== routeInfo.windowType ||
      filePath !== routeInfo.filePath ||
      trackParam !== routeInfo.trackParam ||
      folderParam !== routeInfo.folderParam ||
      queryParam !== routeInfo.queryParam ||
      artistParam !== routeInfo.artistParam ||
      titleParam !== routeInfo.titleParam ||
      albumParam !== routeInfo.albumParam ||
      durationParam !== routeInfo.durationParam ||
      pluginParam !== routeInfo.pluginParam
    ) {
      setRouteInfo({
        windowType,
        filePath,
        trackParam,
        folderParam,
        queryParam,
        artistParam,
        titleParam,
        albumParam,
        durationParam,
        pluginParam,
      });
    }
  }, []);

  // Set theme & accent color: live sync from main player window + SQLite fallback
  useEffect(() => {
    let unlistenAccent: (() => void) | undefined;
    let unlistenTheme: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;

    listen<{ accentColor: string }>("accent-color-changed", (e) => {
      if (e.payload?.accentColor) {
        applyAccentColor(e.payload.accentColor);
      }
    }).then((fn) => {
      unlistenAccent = fn;
    });

    listen<{ themeId: string }>("theme-changed", (e) => {
      if (e.payload?.themeId) {
        applyThemeToDocument(e.payload.themeId);
      }
    }).then((fn) => {
      unlistenTheme = fn;
    });

    listen<{ key: string; value: string }>("settings-changed", (e) => {
      if (e.payload?.key === "ui_theme") {
        applyThemeToDocument(e.payload.value);
      }
    }).then((fn) => {
      unlistenSettings = fn;
    });

    invokeGetAllSettings().then((all) => {
      applyThemeToDocument(all.ui_theme);
      const active = all.active_accent_color || all.accent_color;
      if (active && !document.documentElement.style.getPropertyValue("--accent-color")) {
        applyAccentColor(active);
      }
    });

    return () => {
      if (unlistenAccent) unlistenAccent();
      if (unlistenTheme) unlistenTheme();
      if (unlistenSettings) unlistenSettings();
    };
  }, []);

  // Escape key handler to close subwindow
  useEffect(() => {
    if (!routeInfo.windowType || routeInfo.windowType === "mini-widget") return;
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        closeCurrentSubwindow();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [routeInfo.windowType]);

  // Persist subwindow size upon user resize (debounced)
  useEffect(() => {
    if (!routeInfo.windowType || routeInfo.windowType === "mini-widget") return;
    const g = window as any;
    const label = g.__SUBWINDOW_LABEL__ || routeInfo.windowType;
    if (!label) return;

    let timer: any = null;
    const handleResize = () => {
      clearTimeout(timer);
      timer = setTimeout(async () => {
        try {
          const w = window.outerWidth || window.innerWidth;
          const h = window.outerHeight || window.innerHeight;
          if (w >= 400 && h >= 300) {
            const key = label.startsWith("tageditor") || label.startsWith("tag-editor")
              ? "tag_editor"
              : label;
            await invokeSaveSetting(`window_size_${key}`, `${w},${h}`);
          }
        } catch {}
      }, 400);
    };

    window.addEventListener("resize", handleResize);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("resize", handleResize);
    };
  }, [routeInfo.windowType]);

  // Live sync active track cover art backdrop across all subwindows (used by Nordic Frosted Glass)
  const [subCoverBase, setSubCoverBase] = useState<string>("");
  const [subCoverIncoming, setSubCoverIncoming] = useState<string | null>(null);
  const [subCoverFading, setSubCoverFading] = useState(false);
  const subCoverBaseRef = useRef<string>("");
  const subCoverFadeRef = useRef<number | null>(null);

  useEffect(() => {
    if (!routeInfo.windowType || routeInfo.windowType === "main" || routeInfo.windowType === "mini-widget") {
      return;
    }

    let unlistenCover: (() => void) | undefined;
    let raf1 = 0;
    let raf2 = 0;

    const applyNextCover = (nextCover: string) => {
      if (!nextCover) {
        subCoverBaseRef.current = "";
        setSubCoverBase("");
        setSubCoverIncoming(null);
        setSubCoverFading(false);
        return;
      }
      if (nextCover === subCoverBaseRef.current) return;

      if (!subCoverBaseRef.current) {
        subCoverBaseRef.current = nextCover;
        setSubCoverBase(nextCover);
        return;
      }

      if (subCoverFadeRef.current) {
        window.clearTimeout(subCoverFadeRef.current);
        subCoverFadeRef.current = null;
      }

      setSubCoverIncoming(nextCover);
      setSubCoverFading(false);

      raf1 = requestAnimationFrame(() => {
        raf2 = requestAnimationFrame(() => {
          setSubCoverFading(true);
        });
      });

      subCoverFadeRef.current = window.setTimeout(() => {
        subCoverBaseRef.current = nextCover;
        setSubCoverBase(nextCover);
        setSubCoverIncoming(null);
        setSubCoverFading(false);
        subCoverFadeRef.current = null;
      }, 680);
    };

    listen<{ coverUrl?: string }>("active-cover-changed", (e) => {
      applyNextCover(e.payload?.coverUrl || "");
    }).then((fn) => {
      unlistenCover = fn;
      emit("request-active-cover").catch(() => {});
    });

    return () => {
      if (unlistenCover) unlistenCover();
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
      if (subCoverFadeRef.current) {
        window.clearTimeout(subCoverFadeRef.current);
        subCoverFadeRef.current = null;
      }
    };
  }, [routeInfo.windowType]);

  // Reveal subwindow smoothly once rendered to prevent any white blink or flash
  useEffect(() => {
    if (routeInfo.windowType && routeInfo.windowType !== "main") {
      const showTimer = setTimeout(async () => {
        try {
          const win = getCurrentWindow();
          await win.show();
          if (routeInfo.windowType !== "mini-widget") {
            await win.setFocus();
          }
        } catch {}
      }, 40);
      return () => clearTimeout(showTimer);
    }
  }, [routeInfo.windowType]);

  const { windowType, filePath } = routeInfo;

  const renderContent = () => {
    if (windowType === "mini-widget") {
      return <MiniPlayerWidget />;
    }

    if (windowType === "settings") {
      return <StandaloneSettings />;
    }

    if (windowType === "equalizer") {
      return <StandaloneEqualizer />;
    }

    if (windowType === "tag-editor") {
      return <StandaloneTagEditor filePath={filePath || ""} />;
    }

    if (windowType === "folder-browser") {
      return <StandaloneFolderBrowser initialFolder={routeInfo.folderParam} />;
    }

    if (windowType === "playlists") {
      return <StandalonePlaylists track={routeInfo.trackParam} />;
    }

    if (windowType === "flac-downloader") {
      return <StandaloneFlacDownloader />;
    }

    if (windowType === "ym-downloader") {
      return <StandaloneYmDownloader />;
    }

    if (windowType === "library") {
      return <StandaloneLibrary />;
    }

    if (windowType === "plugin-host") {
      return <StandalonePluginHost pluginName={routeInfo.pluginParam || ""} />;
    }

    if (windowType === "cover-search") {
      return <OnlineCoverSearchWindow initialQuery={routeInfo.queryParam || ""} />;
    }

    if (windowType === "track-search") {
      return (
        <OnlineTrackSearchWindow
          initialArtist={routeInfo.artistParam || ""}
          initialTitle={routeInfo.titleParam || ""}
          initialAlbum={routeInfo.albumParam || ""}
          initialDuration={routeInfo.durationParam || ""}
        />
      );
    }

    if (windowType === "move-folder") {
      return <MoveTrackWindow filePath={filePath || ""} initialFolder={routeInfo.folderParam || undefined} />;
    }

    // Fallback to Main Player App
    return <App />;
  };

  const isSubwindowWithBackdrop = windowType && windowType !== "main" && windowType !== "mini-widget";

  if (isSubwindowWithBackdrop) {
    return (
      <ErrorBoundary>
        <div className="subwindow-theme-host">
          {subCoverBase && (
            <div
              className="window-cover-ambient window-cover-ambient-base"
              style={{ backgroundImage: `url(${subCoverBase})` }}
              aria-hidden="true"
            />
          )}
          {subCoverIncoming && (
            <div
              className={`window-cover-ambient window-cover-ambient-incoming ${subCoverFading ? "fading-in" : ""}`}
              style={{ backgroundImage: `url(${subCoverIncoming})` }}
              aria-hidden="true"
            />
          )}
          <div className="subwindow-theme-content">{renderContent()}</div>
        </div>
      </ErrorBoundary>
    );
  }

  return <ErrorBoundary>{renderContent()}</ErrorBoundary>;
};

export default WindowRouter;
