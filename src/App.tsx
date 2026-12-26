import React, { useState, useEffect, useCallback, useRef } from "react";
import { TitleBar } from "./components/TitleBar";
import { Sidebar } from "./components/Sidebar";
import { NowPlaying } from "./components/NowPlaying";
import { Playlist } from "./components/Playlist";
import { Controls } from "./components/Controls";
import { EqualizerModal } from "./components/EqualizerModal";
import {
  ACTIVE_PRESET_SETTING_KEY,
  CUSTOM_PRESETS_SETTING_KEY,
  CustomEqPreset,
  DEFAULT_GAINS_SETTING_KEY,
  DEFAULT_PRESET_SETTING_KEY,
  EQ_PRESETS,
  EqActivePresetId,
  GENRE_MAPPINGS_SETTING_KEY,
  GenreEqMapping,
  gainsMatch,
  getPrimaryGenre,
  inferInitialActivePreset,
  parseCustomEqPresets,
  parseGenreEqMappings,
  resolveAutoGenrePreset,
  resolveDefaultPresetState,
} from "./utils/eqPresets";
import { FolderBrowserModal } from "./components/FolderBrowserModal";
import { FirstLaunchModal } from "./components/FirstLaunchModal";
import { TagEditorModal, parseGenreList } from "./components/TagEditorModal";
import { PlaylistsModal } from "./components/PlaylistsModal";
import { SettingsModal } from "./components/SettingsModal";
import { EmbeddedPluginSlot } from "./components/EmbeddedPluginSlot";
import { Track, SidebarTab } from "./types";
import { listen, emit } from "@tauri-apps/api/event";
import { AccentSoftenMode, normalizeSoftenMode, softenAccentColor } from "./utils/colorExtractor";
import { applyThemeToDocument, normalizeThemeId, ThemeId } from "./themes/registry";
import { applyAccentColorCssVars } from "./utils/windowHelpers";
import { safeListen } from "./utils/audioBridge";
import { SettingsIcon } from "./assets/icons";
import {
  invokePlayTrack,
  invokePause,
  invokeResume,
  invokeSeek,
  invokeSetVolume,
  invokeSetEqualizerGains,
  invokeSetEqualizerEnabled,
  invokeSetCrossfadeDuration,
  invokeSetFadeDuration,
  invokeSetLoudnessNormalizationMode,
  LoudnessNormalizationMode,
  invokeStartWebServer,
  invokeGetPlaylistTracks,
  invokeGetTrackByFilepath,
  invokeRemoveTrackFromCustomPlaylist,
  invokeToggleFavorite,
  invokeSaveSessionState,
  invokeGetSessionState,
  invokeGetSimilarTracks,
  invokeAnalyzeLibraryBatch,
  invokeGetLibraryFolder,
  invokeGetFolderTracks,
  invokeGetTrackCover,
  getCachedTrackCover,
  invokeGetTrackTags,
  invokeGetPlaybackStatus,
  invokeAcknowledgeTrackEnded,
  invokeSaveSetting,
  invokeGetSetting,
  invokeGetAllSettings,
  invokeOpenSubwindow,
  invokeGetMainWindowLockState,
  MainWindowLockState,
  invokeGetPlugins,
  DiscoveredPluginDto,
  invokeSyncWebServerState,
  invokeStartBackgroundScan,
  ScanProgressPayload,
  invokeSetAudioOutputDevice,
  AppUpdateStateDto,
  invokeGetCachedUpdateState,
  invokeCheckAppUpdate,
  invokeDismissUpdateBadge,
} from "./utils/audioBridge";
import "./App.css";

// Playlist sort / shuffle algorithms matching original MusicPlayer2 logic
function applySortToTracks(trackList: Track[], mode: string): Track[] {
  const list = [...trackList];
  if (mode === "artist") {
    list.sort((a, b) =>
      (a.artist || "").localeCompare(b.artist || "") ||
      (a.album || "").localeCompare(b.album || "") ||
      (a.title || "").localeCompare(b.title || "")
    );
  } else if (mode === "title") {
    list.sort((a, b) =>
      (a.title || "").localeCompare(b.title || "") ||
      (a.artist || "").localeCompare(b.artist || "") ||
      (a.album || "").localeCompare(b.album || "")
    );
  } else if (mode === "newest") {
    list.sort((a, b) => (Number(b.dateAdded) || 0) - (Number(a.dateAdded) || 0));
  } else if (mode === "shuffle") {
    for (let i = list.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [list[i], list[j]] = [list[j], list[i]];
    }
  }
  return list;
}

export const App: React.FC = () => {
  const [tracks, setTracks] = useState<Track[]>([]);
  const tracksRef = useRef<Track[]>([]);
  tracksRef.current = tracks;
  const loadedKindRef = useRef<string>("");
  const [currentTrack, setCurrentTrack] = useState<Track | null>(null);
  const [activeTab, setActiveTab] = useState<SidebarTab>("recently_added");
  const [activePlaylistKind, setActivePlaylistKind] = useState<string>("recently_added");
  const [playlistTitle, setPlaylistTitle] = useState<string>("Недавно добавленные");
  const isSessionRestoredRef = useRef<boolean>(false);
  const [isPlaying, setIsPlaying] = useState<boolean>(false);
  const [currentTime, setCurrentTime] = useState<number>(0);
  const [volume, setVolume] = useState<number>(() => {
    try {
      const v = localStorage.getItem("sf_volume");
      return v !== null ? Number(v) : 75;
    } catch {
      return 75;
    }
  });
  const [repeatMode, setRepeatMode] = useState<"off" | "all" | "one">(() => {
    try {
      const r = localStorage.getItem("sf_repeat_mode");
      if (r === "off" || r === "all" || r === "one") return r as "off" | "all" | "one";
    } catch {}
    return "all";
  });
  const [sortMode, setSortMode] = useState<string>("artist");

  // Settings & Appearance state
  const [accentColor, setAccentColor] = useState<string>("#fbbf24");
  const [displayedAccentColor, setDisplayedAccentColor] = useState<string>("#fbbf24");
  const [dynamicColorEnabled, setDynamicColorEnabled] = useState<boolean>(true);
  const [softenAccentMode, setSoftenAccentMode] = useState<AccentSoftenMode>("off");
  const extractedAccentRef = useRef<string | null>(null);
  const [coverLoadingPath, setCoverLoadingPath] = useState<string | null>(null);
  const [playlistDisplayMode, setPlaylistDisplayMode] = useState<"artist_top" | "title_top">("artist_top");
  const [showBitrateBadge, setShowBitrateBadge] = useState<boolean>(true);
  const [maxSimilarTracks, setMaxSimilarTracks] = useState<number>(100);
  const [similarityPrecision, setSimilarityPrecision] = useState<number>(20);
  const [languageFilter, setLanguageFilter] = useState<string>("off");
  const [miniWidgetOnMinimize, setMiniWidgetOnMinimize] = useState<boolean>(false);
  const [hasUpdateBadge, setHasUpdateBadge] = useState<boolean>(false);
  const [currentThemeId, setCurrentThemeId] = useState<ThemeId>(() =>
    normalizeThemeId(typeof document !== "undefined" ? document.documentElement.getAttribute("data-theme") : null)
  );
  const pendingUpdateVersionRef = useRef<string | null>(null);

  // Main window lock state while a music downloader plugin window is active
  const [mainLockState, setMainLockState] = useState<{
    locked: boolean;
    pluginLabel?: string | null;
    pluginTitle?: string | null;
  }>({ locked: false });
  const mainLockRef = useRef<boolean>(false);
  mainLockRef.current = mainLockState.locked;

  // Global Toast Notification
  const [toast, setToast] = useState<{ message: string; type: "info" | "warning" | "error"; id: number } | null>(null);
  const toastTimerRef = useRef<any>(null);
  const showToast = useCallback((message: string, type: "info" | "warning" | "error" = "info", durationMs: number = 4500) => {
    if (toastTimerRef.current) {
      clearTimeout(toastTimerRef.current);
    }
    const id = Date.now();
    setToast({ message, type, id });
    toastTimerRef.current = setTimeout(() => {
      setToast((prev) => (prev && prev.id === id ? null : prev));
    }, durationMs);
  }, []);

  // Top TitleBar notice for discovered tracks (shown left of sort dropdown)
  const [titleBarSyncNotice, setTitleBarSyncNotice] = useState<string | null>(null);
  const titleBarNoticeTimerRef = useRef<any>(null);
  const dismissTitleBarSyncNotice = useCallback(() => {
    if (titleBarNoticeTimerRef.current) {
      clearTimeout(titleBarNoticeTimerRef.current);
      titleBarNoticeTimerRef.current = null;
    }
    setTitleBarSyncNotice(null);
  }, []);

  const showTitleBarSyncNotice = useCallback((message: string, durationMs: number = 10000) => {
    if (titleBarNoticeTimerRef.current) {
      clearTimeout(titleBarNoticeTimerRef.current);
    }
    setTitleBarSyncNotice(message);
    titleBarNoticeTimerRef.current = setTimeout(() => {
      titleBarNoticeTimerRef.current = null;
      setTitleBarSyncNotice(null);
    }, durationMs);
  }, []);

  // Background scan & playlist loading progress state for bottom running bar
  const [isPlaylistLoading, setIsPlaylistLoading] = useState<boolean>(false);
  const [bgScanProgress, setBgScanProgress] = useState<ScanProgressPayload | null>(null);
  const loadingCounterRef = useRef<number>(0);
  const beginLoading = useCallback(() => {
    loadingCounterRef.current += 1;
    setIsPlaylistLoading(true);
  }, []);
  const endLoading = useCallback(() => {
    loadingCounterRef.current = Math.max(0, loadingCounterRef.current - 1);
    if (loadingCounterRef.current === 0) {
      setIsPlaylistLoading(false);
    }
  }, []);

  // Modals state
  const [isEqModalOpen, setIsEqModalOpen] = useState<boolean>(false);
  const [isFolderModalOpen, setIsFolderModalOpen] = useState<boolean>(false);
  const [isFirstLaunchOpen, setIsFirstLaunchOpen] = useState<boolean>(false);
  const [isPlaylistsModalOpen, setIsPlaylistsModalOpen] = useState<boolean>(false);
  const [isSettingsModalOpen, setIsSettingsModalOpen] = useState<boolean>(false);
  const [trackToAddToPlaylist, setTrackToAddToPlaylist] = useState<string | null>(null);
  const [tagEditorFilePath, setTagEditorFilePath] = useState<string | null>(null);
  const [eqGains, setEqGains] = useState<number[]>([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
  const eqGainsRef = useRef<number[]>(eqGains);
  eqGainsRef.current = eqGains;
  const [isEqEnabled, setIsEqEnabled] = useState<boolean>(true);
  const [isAutoGenre, setIsAutoGenre] = useState<boolean>(true);
  const isAutoGenreRef = useRef<boolean>(isAutoGenre);
  isAutoGenreRef.current = isAutoGenre;
  const eqCustomPresetsRef = useRef<CustomEqPreset[]>([]);
  const eqGenreMappingsRef = useRef<GenreEqMapping[]>([]);
  const eqActivePresetRef = useRef<EqActivePresetId>("builtin:Flat");
  const eqDefaultPresetRef = useRef<EqActivePresetId>("builtin:Flat");
  const eqDefaultGainsRef = useRef<number[]>([...EQ_PRESETS.Flat]);
  const [enabledPlugins, setEnabledPlugins] = useState<string[]>([]);
  const [pluginsList, setPluginsList] = useState<DiscoveredPluginDto[]>([]);

  const refreshPlugins = useCallback(async () => {
    try {
      const list = await invokeGetPlugins();
      setPluginsList(list);
      setEnabledPlugins(list.filter((p) => p.is_enabled).map((p) => p.name));
    } catch {}
  }, []);

  useEffect(() => {
    refreshPlugins();
    let unlisten: (() => void) | undefined;
    listen("plugins-changed", () => {
      refreshPlugins();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [refreshPlugins]);

  // Load tracks for playlist kind (supports normal playlists and folder playlists)
  const playlistLoadSeqRef = useRef(0);
  const loadPlaylistTracks = useCallback(async (kind: string, overrideSort?: string) => {
    const reqSeq = ++playlistLoadSeqRef.current;
    beginLoading();
    try {
      const currentSort = overrideSort || sortMode;
      let loaded: Track[] = [];
      if (kind.startsWith("folder:")) {
        const folderPath = kind.replace("folder:", "");
        const folderTracks = await invokeGetFolderTracks(folderPath);
        if (folderTracks && folderTracks.length > 0) {
          loaded = folderTracks;
        }
      } else {
        const dbTracks = await invokeGetPlaylistTracks(kind);
        if (dbTracks && dbTracks.length > 0) {
          loaded = dbTracks;
        }
      }

      if (reqSeq !== playlistLoadSeqRef.current) {
        return null;
      }

      // Never re-shuffle an already shuffled playlist during background refreshes / watcher updates!
      if (
        currentSort === "shuffle" &&
        !overrideSort &&
        loadedKindRef.current === kind &&
        tracksRef.current.length > 0
      ) {
        const orderMap = new Map<string, number>();
        tracksRef.current.forEach((t, idx) => {
          if (t.filePath) orderMap.set(t.filePath, idx);
        });
        const existing: Track[] = [];
        const newlyAdded: Track[] = [];
        for (const item of loaded) {
          if (item.filePath && orderMap.has(item.filePath)) {
            existing.push(item);
          } else {
            newlyAdded.push(item);
          }
        }
        existing.sort((a, b) => (orderMap.get(a.filePath || "") ?? 0) - (orderMap.get(b.filePath || "") ?? 0));
        const merged = [...existing, ...newlyAdded];
        loadedKindRef.current = kind;
        setTracks(merged);
        return merged;
      }

      const sorted = applySortToTracks(loaded, currentSort);
      loadedKindRef.current = kind;
      setTracks(sorted);
      return sorted;
    } finally {
      endLoading();
    }
  }, [sortMode, beginLoading, endLoading]);

  const handleSortModeChange = (newMode: string) => {
    setSortMode(newMode);
    invokeSaveSetting("playlist_sort_mode", newMode);
    const sorted = applySortToTracks(tracks, newMode);
    setTracks(sorted);
  };

  // Check first-launch & trigger silent incremental check for new/changed/removed files on startup
  useEffect(() => {
    let cancelled = false;
    let startupScanTimer: ReturnType<typeof setTimeout> | null = null;
    (async () => {
      try {
        const folder = await invokeGetLibraryFolder();
        if (cancelled) return;
        if (!folder || folder.trim() === "") {
          setIsFirstLaunchOpen(true);
        } else {
          startupScanTimer = setTimeout(() => {
            if (!cancelled) {
              invokeStartBackgroundScan(folder, false, true).catch(() => {});
            }
          }, 1200);
        }
      } catch (err) {
        console.warn("First launch check error:", err);
      }
    })();
    return () => {
      cancelled = true;
      if (startupScanTimer) clearTimeout(startupScanTimer);
    };
  }, []);

  // Background GitHub release check on startup (3d interval, 9d if update already pending)
  useEffect(() => {
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | null = null;
    let unlistenUpdate: (() => void) | undefined;

    const applyUpdateDto = (dto: AppUpdateStateDto | null | undefined) => {
      if (cancelled || !dto) return;
      pendingUpdateVersionRef.current = dto.available?.version ?? null;
      setHasUpdateBadge(Boolean(dto.has_update && dto.available && !dto.badge_dismissed));
    };

    invokeGetCachedUpdateState().then(applyUpdateDto);
    listen<AppUpdateStateDto>("app-update-state-changed", (e) => {
      applyUpdateDto(e.payload);
    }).then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlistenUpdate = fn;
      }
    });

    timer = setTimeout(() => {
      if (!cancelled) {
        invokeCheckAppUpdate(false).then(applyUpdateDto);
      }
    }, 2500);

    return () => {
      cancelled = true;
      if (timer) clearTimeout(timer);
      if (unlistenUpdate) unlistenUpdate();
    };
  }, []);

  // Restore persistent settings from SQLite
  useEffect(() => {
    (async () => {
      try {
        const all = await invokeGetAllSettings();
        applyThemeToDocument(all.ui_theme);
        setCurrentThemeId(normalizeThemeId(all.ui_theme));
        if (all.accent_color) {
          setAccentColor(all.accent_color);
        }
        const dynRaw = all.dynamic_accent_color ?? all.dynamic_color;
        if (dynRaw !== undefined) {
          setDynamicColorEnabled(dynRaw === "true" || dynRaw === "1");
        }
        if (all.soften_accent_color !== undefined) {
          setSoftenAccentMode(normalizeSoftenMode(all.soften_accent_color));
        }
        if (all.playlist_display_mode) {
          setPlaylistDisplayMode(all.playlist_display_mode as any);
        }
        if (all.show_bitrate_badge !== undefined) {
          setShowBitrateBadge(all.show_bitrate_badge === "true" || all.show_bitrate_badge === "1");
        }
        if (all.playlist_sort_mode) {
          setSortMode(all.playlist_sort_mode);
        }
        if (all.mini_widget_on_minimize !== undefined) {
          setMiniWidgetOnMinimize(all.mini_widget_on_minimize === "true" || all.mini_widget_on_minimize === "1");
        }
      } catch (err) {
        console.warn("Load settings error:", err);
      }
    })();
  }, []);

  // Automatically fetch & attach cover art for currently playing track (single deduplicated source)
  useEffect(() => {
    const targetPath = currentTrack?.filePath;
    if (!targetPath || currentTrack?.coverUrl) {
      setCoverLoadingPath((prev) => (prev && prev === targetPath ? null : prev));
      return;
    }

    let cancelled = false;
    setCoverLoadingPath(targetPath);

    invokeGetTrackCover(targetPath).then((coverUrl) => {
      if (cancelled) return;
      if (coverUrl) {
        setCurrentTrack((prev) =>
          prev && prev.filePath === targetPath ? { ...prev, coverUrl } : prev
        );
        setTracks((prev) =>
          prev.map((t) => (t.filePath === targetPath ? { ...t, coverUrl } : t))
        );
      }
      setCoverLoadingPath((prev) => (prev === targetPath ? null : prev));
    });

    return () => {
      cancelled = true;
    };
  }, [currentTrack?.filePath, currentTrack?.coverUrl]);

  // Smooth cross-fade for full-window album art backdrop (prevents blue flash while next cover loads)
  const [windowCoverBase, setWindowCoverBase] = useState<string>("");
  const [windowCoverIncoming, setWindowCoverIncoming] = useState<string | null>(null);
  const [windowCoverFading, setWindowCoverFading] = useState(false);
  const windowCoverBaseRef = useRef<string>("");
  const windowCoverFadeRef = useRef<number | null>(null);

  useEffect(() => {
    const nextCover = currentTrack?.coverUrl || "";
    const isLoading = Boolean(
      currentTrack?.filePath && !currentTrack?.coverUrl && coverLoadingPath === currentTrack.filePath
    );

    if (isLoading) {
      return;
    }

    if (!nextCover) {
      if (!windowCoverBaseRef.current) return;
      const clearTimer = window.setTimeout(() => {
        windowCoverBaseRef.current = "";
        setWindowCoverBase("");
        setWindowCoverIncoming(null);
        setWindowCoverFading(false);
        emit("active-cover-changed", { coverUrl: "" }).catch(() => {});
      }, 320);
      return () => window.clearTimeout(clearTimer);
    }

    if (nextCover === windowCoverBaseRef.current) {
      return;
    }

    if (!windowCoverBaseRef.current) {
      windowCoverBaseRef.current = nextCover;
      setWindowCoverBase(nextCover);
      emit("active-cover-changed", { coverUrl: nextCover }).catch(() => {});
      return;
    }

    if (windowCoverFadeRef.current) {
      window.clearTimeout(windowCoverFadeRef.current);
      windowCoverFadeRef.current = null;
    }

    setWindowCoverIncoming(nextCover);
    setWindowCoverFading(false);
    emit("active-cover-changed", { coverUrl: nextCover }).catch(() => {});

    let raf2 = 0;
    const raf1 = requestAnimationFrame(() => {
      raf2 = requestAnimationFrame(() => {
        setWindowCoverFading(true);
      });
    });

    windowCoverFadeRef.current = window.setTimeout(() => {
      windowCoverBaseRef.current = nextCover;
      setWindowCoverBase(nextCover);
      setWindowCoverIncoming(null);
      setWindowCoverFading(false);
      windowCoverFadeRef.current = null;
    }, 680);

    return () => {
      cancelAnimationFrame(raf1);
      cancelAnimationFrame(raf2);
    };
  }, [currentTrack?.filePath, currentTrack?.coverUrl, coverLoadingPath]);

  // Reply to newly opened subwindows requesting the current active cover
  useEffect(() => {
    const unlistenCoverReq = safeListen("request-active-cover", () => {
      emit("active-cover-changed", { coverUrl: windowCoverBaseRef.current || "" }).catch(() => {});
    });
    const unlistenScannerReq = safeListen("request-first-launch-scanner", () => {
      setIsFirstLaunchOpen(true);
    });
    return () => {
      unlistenCoverReq();
      unlistenScannerReq();
    };
  }, []);

  // Helper function to apply accent color (with optional softening) to CSS variables and notify subwindows
  const applyAccentColor = useCallback((rawHex: string, modeOverride?: AccentSoftenMode) => {
    if (!rawHex) return;
    const activeTheme = normalizeThemeId(document.documentElement.getAttribute("data-theme"));
    let targetHex = rawHex;
    let effectiveMode = modeOverride !== undefined ? modeOverride : softenAccentMode;
    if (activeTheme === "monochrome-noir") {
      targetHex = "#ffffff";
      effectiveMode = "off";
    } else if (activeTheme === "crimson-gloss") {
      targetHex = "#f50a3a";
      effectiveMode = "off";
    }
    const effectiveHex = softenAccentColor(targetHex, effectiveMode);
    setDisplayedAccentColor(effectiveHex);
    applyAccentColorCssVars(effectiveHex);
    emit("accent-color-changed", { accentColor: effectiveHex }).catch(() => {});
    invokeSaveSetting("active_accent_color", effectiveHex);
  }, [softenAccentMode]);

  const handleAccentExtracted = useCallback((colorHex: string | null) => {
    extractedAccentRef.current = colorHex;
    if (dynamicColorEnabled) {
      applyAccentColor(colorHex || accentColor);
    }
  }, [dynamicColorEnabled, accentColor, applyAccentColor]);

  // Keep currentThemeId strictly synced with DOM data-theme and theme-changed events
  useEffect(() => {
    const syncThemeFromDom = () => {
      setCurrentThemeId(normalizeThemeId(document.documentElement.getAttribute("data-theme")));
    };
    const observer = new MutationObserver(syncThemeFromDom);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    const unlistenThemeChanged = safeListen<{ themeId?: string }>("theme-changed", (e) => {
      if (e.payload?.themeId) {
        applyThemeToDocument(e.payload.themeId);
        setCurrentThemeId(normalizeThemeId(e.payload.themeId));
      }
    });
    return () => {
      observer.disconnect();
      unlistenThemeChanged();
    };
  }, []);

  // Re-apply active accent whenever static color, dynamic mode, softening mode, or theme changes
  useEffect(() => {
    const baseColor = dynamicColorEnabled ? (extractedAccentRef.current || accentColor) : accentColor;
    applyAccentColor(baseColor);
  }, [dynamicColorEnabled, accentColor, softenAccentMode, currentThemeId, applyAccentColor]);

  // Restore saved session on startup (runs once on mount)
  useEffect(() => {
    (async () => {
      try {
        const session = await invokeGetSessionState();
        if (session) {
          const savedVolSetting = await invokeGetSetting("playback_volume");
          if (savedVolSetting) {
            const v = parseInt(savedVolSetting);
            if (!isNaN(v)) {
              setVolume(v);
              invokeSetVolume(v / 100.0);
            }
          } else if (session.volume !== undefined && session.volume !== null) {
            const vol = Math.round(session.volume * 100);
            setVolume(vol);
            invokeSetVolume(session.volume);
          }
          const savedRepeatSetting = await invokeGetSetting("playback_repeat_mode");
          if (savedRepeatSetting === "off" || savedRepeatSetting === "all" || savedRepeatSetting === "one") {
            setRepeatMode(savedRepeatSetting);
          } else if (session.is_repeat !== undefined && session.is_repeat !== null) {
            setRepeatMode(session.is_repeat ? "all" : "off");
          }
          const allSettings = await invokeGetAllSettings();
          let currentEqEnabled = true;
          if (allSettings.eq_enabled !== undefined) {
            currentEqEnabled = allSettings.eq_enabled === "true" || allSettings.eq_enabled === "1";
          } else if (session.eq_enabled !== undefined && session.eq_enabled !== null) {
            currentEqEnabled = session.eq_enabled;
          }
          setIsEqEnabled(currentEqEnabled);
          invokeSetEqualizerEnabled(currentEqEnabled);

          let currentEqGains = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
          if (allSettings.eq_gains) {
            try {
              const parsed = JSON.parse(allSettings.eq_gains);
              if (Array.isArray(parsed) && parsed.length === 10) currentEqGains = parsed;
            } catch {}
          } else if (session.eq_gains && session.eq_gains.length === 10) {
            currentEqGains = session.eq_gains;
          }
          setEqGains(currentEqGains);
          invokeSetEqualizerGains(currentEqGains);

          if (allSettings.eq_auto_genre !== undefined) {
            const autoEn = allSettings.eq_auto_genre === "true" || allSettings.eq_auto_genre === "1";
            setIsAutoGenre(autoEn);
            isAutoGenreRef.current = autoEn;
          }
          eqCustomPresetsRef.current = parseCustomEqPresets(allSettings[CUSTOM_PRESETS_SETTING_KEY]);
          eqGenreMappingsRef.current = parseGenreEqMappings(allSettings[GENRE_MAPPINGS_SETTING_KEY]);
          eqGainsRef.current = [...currentEqGains];
          eqActivePresetRef.current = inferInitialActivePreset(
            currentEqGains,
            allSettings[ACTIVE_PRESET_SETTING_KEY],
            eqCustomPresetsRef.current
          );

          let parsedDefaultGains = [...currentEqGains];
          if (allSettings[DEFAULT_GAINS_SETTING_KEY]) {
            try {
              const dg = JSON.parse(allSettings[DEFAULT_GAINS_SETTING_KEY]);
              if (Array.isArray(dg) && dg.length === 10) parsedDefaultGains = dg;
            } catch {}
          }
          eqDefaultGainsRef.current = parsedDefaultGains;
          eqDefaultPresetRef.current = allSettings[DEFAULT_PRESET_SETTING_KEY]
            ? inferInitialActivePreset(
                parsedDefaultGains,
                allSettings[DEFAULT_PRESET_SETTING_KEY],
                eqCustomPresetsRef.current
              )
            : eqActivePresetRef.current;

          if (!allSettings[DEFAULT_PRESET_SETTING_KEY]) {
            invokeSaveSetting(DEFAULT_PRESET_SETTING_KEY, eqDefaultPresetRef.current);
            invokeSaveSetting(DEFAULT_GAINS_SETTING_KEY, JSON.stringify(eqDefaultGainsRef.current));
          }
          const rawSavedKind = (await invokeGetSetting("active_playlist_kind")) || session.active_playlist_id || session.active_tab || "recently_added";
          const savedTitle = (await invokeGetSetting("active_playlist_title")) || "";
          const savedKind =
            rawSavedKind === "recently_added" && savedTitle === "Вся музыка"
              ? "all"
              : rawSavedKind;
          setActivePlaylistKind(savedKind);
          activePlaylistKindRef.current = savedKind;
          if (savedKind !== rawSavedKind) {
            invokeSaveSetting("active_playlist_kind", savedKind);
          }

          if (savedKind === "all") {
            setActiveTab("folder");
            setPlaylistTitle(savedTitle || "Вся музыка");
          } else if (savedKind === "favorites") {
            setActiveTab("favorites");
            setPlaylistTitle(savedTitle || "Избранное");
          } else if (savedKind === "top") {
            setActiveTab("top");
            setPlaylistTitle(savedTitle || "Топ треков");
          } else if (savedKind.startsWith("custom:")) {
            setActiveTab("playlists");
            setPlaylistTitle(savedTitle || "Мой плейлист");
          } else if (savedKind.startsWith("folder:")) {
            const folderPath = savedKind.replace("folder:", "");
            const folderName = folderPath.split(/[/\\]/).filter(Boolean).pop() || folderPath;
            setPlaylistTitle(savedTitle || `Папка: ${folderName}`);
            setActiveTab("folder");
          } else if (savedKind.startsWith("artist:")) {
            const artist = savedKind.replace("artist:", "");
            setPlaylistTitle(savedTitle || `Исполнитель: ${artist}`);
            setActiveTab("playlists");
          } else if (savedKind === "similar") {
            setActiveTab("playlists");
            setPlaylistTitle(savedTitle || "Похожие треки");
          } else {
            setActiveTab("recently_added");
            setPlaylistTitle(savedTitle || "Недавно добавленные");
          }

          const loaded = await loadPlaylistTracks(savedKind, allSettings.playlist_sort_mode || undefined);
          if (loaded && loaded.length > 0) {
            let trackToPlay: Track = loaded[0];
            let startPosMs = 0;
            if (session.active_track_filepath) {
              const norm = (p: string | null | undefined) => (p || "").replace(/\\/g, "/").toLowerCase();
              const matched = loaded.find((t: Track) => norm(t.filePath) === norm(session.active_track_filepath));
              if (matched) {
                trackToPlay = matched;
                if (session.position_ms) {
                  startPosMs = session.position_ms;
                }
              }
            }

            if (trackToPlay && trackToPlay.filePath) {
              let startMs = startPosMs;
              const posSec = Math.floor(startPosMs / 1000);
              if ((trackToPlay.duration || 0) > 0 && posSec >= trackToPlay.duration - 2) {
                startMs = 0;
              }
              handleSelectTrackRef.current(trackToPlay, false, startMs);
            }
          }
        } else {
          const loaded = await loadPlaylistTracks("recently_added");
          if (loaded && loaded.length > 0) {
            handleSelectTrackRef.current(loaded[0], false, 0);
          }
        }

        // Restore global settings (Web server auto-start, crossfade, fade, similar count)
        const allSettings = await invokeGetAllSettings();
        if (allSettings.web_server_enabled === "true" || allSettings.web_server_enabled === "1") {
          const port = parseInt(allSettings.web_server_port || "8080", 10) || 8080;
          const allowRemote = allSettings.allow_remote_shutdown === "true";
          invokeStartWebServer(port, allowRemote);
        }
        if (allSettings.crossfade_duration) {
          const cd = parseFloat(allSettings.crossfade_duration);
          if (!isNaN(cd)) invokeSetCrossfadeDuration(cd);
        }
        if (allSettings.fade_duration) {
          const fd = parseFloat(allSettings.fade_duration);
          if (!isNaN(fd)) invokeSetFadeDuration(fd);
        }
        if (allSettings.audio_output_device) {
          invokeSetAudioOutputDevice(allSettings.audio_output_device);
        }
        if (allSettings.loudness_normalization_mode) {
          const m = allSettings.loudness_normalization_mode as LoudnessNormalizationMode;
          if (m === "off" || m === "all" || m === "quiet_only" || m === "loud_only") {
            invokeSetLoudnessNormalizationMode(m);
          }
        } else if (allSettings.loudness_normalization_enabled !== undefined) {
          const fallbackMode: LoudnessNormalizationMode =
            allSettings.loudness_normalization_enabled === "false" ||
            allSettings.loudness_normalization_enabled === "0"
              ? "off"
              : "all";
          invokeSetLoudnessNormalizationMode(fallbackMode);
        }
        if (allSettings.max_similar_tracks) {
          const mst = parseInt(allSettings.max_similar_tracks, 10);
          if (!isNaN(mst)) setMaxSimilarTracks(mst);
        }
        if (allSettings.similarity_precision !== undefined) {
          const sp = parseInt(allSettings.similarity_precision, 10);
          if (!isNaN(sp)) setSimilarityPrecision(sp);
        }
        if (allSettings.language_filter) {
          setLanguageFilter(allSettings.language_filter);
        }
      } catch (err) {
        console.warn("Session restore error:", err);
      } finally {
        isSessionRestoredRef.current = true;
      }
    })();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const currentTimeRef = useRef<number>(0);
  currentTimeRef.current = currentTime;

  const activePlaylistKindRef = useRef<string>(activePlaylistKind);
  activePlaylistKindRef.current = activePlaylistKind;

  const activeTabRef = useRef<SidebarTab>(activeTab);
  activeTabRef.current = activeTab;

  const currentTrackRef = useRef<Track | null>(currentTrack);
  currentTrackRef.current = currentTrack;

  // Immediate save on playlist / tab / track / EQ / volume / repeat change
  useEffect(() => {
    if (!isSessionRestoredRef.current) return;
    invokeSaveSetting("active_playlist_kind", activePlaylistKind);
    if (playlistTitle) {
      invokeSaveSetting("active_playlist_title", playlistTitle);
    }
    invokeSaveSessionState({
      active_tab: activeTab,
      active_playlist_id: activePlaylistKind,
      active_track_filepath: currentTrack?.filePath || null,
      position_ms: Math.round(currentTimeRef.current * 1000),
      volume: volume / 100.0,
      is_repeat: repeatMode !== "off",
      eq_enabled: isEqEnabled,
      eq_preset: null,
      eq_gains: eqGains,
    });
  }, [activeTab, activePlaylistKind, playlistTitle, currentTrack?.filePath, volume, repeatMode, isEqEnabled, eqGains]);

  // Periodic position save every 4 seconds during active playback
  useEffect(() => {
    if (!isPlaying) return;
    const interval = setInterval(() => {
      if (!isSessionRestoredRef.current) return;
      invokeSaveSessionState({
        active_tab: activeTabRef.current,
        active_playlist_id: activePlaylistKindRef.current,
        active_track_filepath: currentTrackRef.current?.filePath || null,
        position_ms: Math.round(currentTimeRef.current * 1000),
        volume: volume / 100.0,
        is_repeat: repeatMode !== "off",
        eq_enabled: isEqEnabled,
        eq_preset: null,
        eq_gains: eqGains,
      });
    }, 4000);
    return () => clearInterval(interval);
  }, [isPlaying, volume, repeatMode, isEqEnabled, eqGains]);

  // Listen to file watcher and scan completion events from Rust backend
  useEffect(() => {
    let cancelled = false;
    let unlistenUpdated: (() => void) | undefined;
    let unlistenChanged: (() => void) | undefined;
    let unlistenProgress: (() => void) | undefined;
    let unlistenCompleted: (() => void) | undefined;
    let unlistenError: (() => void) | undefined;
    let unlistenReset: (() => void) | undefined;

    const refreshActivePlaylist = () => {
      if (!isSessionRestoredRef.current) return;
      const currentKind = activePlaylistKindRef.current;
      if (currentKind === "similar" || currentKind === "single") return;
      loadPlaylistTracksRef.current(currentKind);
    };

    (async () => {
      try {
        const uReset = await listen("library-reset", () => {
          setTracks([]);
        });
        if (cancelled) { uReset(); return; }
        unlistenReset = uReset;

        const uUpdated = await listen("library-updated", () => {
          refreshActivePlaylist();
        });
        if (cancelled) { uUpdated(); return; }
        unlistenUpdated = uUpdated;

        const uChanged = await listen("library-changed", () => {
          refreshActivePlaylist();
        });
        if (cancelled) { uChanged(); return; }
        unlistenChanged = uChanged;

        const uProgress = await listen<ScanProgressPayload>("scan-progress", (event) => {
          const p = event.payload;
          if (!p || p.phase === "finished" || p.is_startup) {
            setBgScanProgress(null);
          } else {
            setBgScanProgress(p);
          }
        });
        if (cancelled) { uProgress(); return; }
        unlistenProgress = uProgress;

        const uError = await listen<string>("scan-error", (event) => {
          setBgScanProgress(null);
          showToast(`Ошибка сканирования: ${event.payload || "неизвестная ошибка"}`, "error");
        });
        if (cancelled) { uError(); return; }
        unlistenError = uError;

        const uCompleted = await listen<any>("scan-completed", async (event) => {
          setBgScanProgress(null);
          setIsFirstLaunchOpen(false);
          const payload = event?.payload || {};
          const silentMode = Boolean(payload.silent_if_unchanged);
          const updatedCount = typeof payload.updated === "number" ? payload.updated : 0;
          const removedCount = typeof payload.removed === "number" ? payload.removed : 0;

          if (silentMode && updatedCount === 0 && removedCount === 0) {
            return;
          }

          if (!isSessionRestoredRef.current) {
            return;
          }

          const currentKind = activePlaylistKindRef.current;
          let loaded: Track[] | null = null;
          if (currentKind !== "similar" && currentKind !== "single") {
            loaded = await loadPlaylistTracksRef.current(currentKind);

            // If current folder/playlist became empty after root change or DB reset, switch to recently_added
            if (
              loaded !== null &&
              loaded.length === 0 &&
              currentKind !== "recently_added" &&
              activePlaylistKindRef.current === currentKind
            ) {
              setActivePlaylistKind("recently_added");
              activePlaylistKindRef.current = "recently_added";
              setActiveTab("recently_added");
              setPlaylistTitle("Недавно добавленные");
              invokeSaveSetting("active_playlist_kind", "recently_added");
              invokeSaveSetting("active_playlist_title", "Недавно добавленные");
              loaded = await loadPlaylistTracksRef.current("recently_added");
            }
          }

          const totalFound = payload.total_found;
          if (updatedCount > 0 && removedCount > 0) {
            showTitleBarSyncNotice(
              `Новых треков: +${updatedCount.toLocaleString()} • удалено: ${removedCount.toLocaleString()}`
            );
          } else if (updatedCount > 0) {
            showTitleBarSyncNotice(`Найдены новые треки: +${updatedCount.toLocaleString()}`);
          } else if (removedCount > 0) {
            showTitleBarSyncNotice(`Удалено треков: ${removedCount.toLocaleString()}`);
          } else if (!silentMode && typeof totalFound === "number" && totalFound > 0) {
            showToast(`Библиотека обновлена: ${totalFound.toLocaleString()} треков`, "info", 3500);
          }

          if (loaded && loaded.length > 0 && !currentTrackRef.current) {
            handleSelectTrackRef.current(loaded[0], false, 0);
          }

          // Trigger background acoustic analysis batch for newly added tracks
          setTimeout(() => {
            invokeAnalyzeLibraryBatch(50);
          }, 1000);
        });
        if (cancelled) { uCompleted(); return; }
        unlistenCompleted = uCompleted;
      } catch (err) {
        console.warn("Event listen not available:", err);
      }
    })();

    return () => {
      cancelled = true;
      if (unlistenReset) unlistenReset();
      if (unlistenUpdated) unlistenUpdated();
      if (unlistenChanged) unlistenChanged();
      if (unlistenProgress) unlistenProgress();
      if (unlistenCompleted) unlistenCompleted();
      if (unlistenError) unlistenError();
    };
  }, [showToast, showTitleBarSyncNotice]);

  // Auto-EQ by first genre: applies explicit mapping if present, otherwise restores the default preset
  const applyAutoGenreEq = useCallback((genres?: string[] | null) => {
    if (!isAutoGenreRef.current) return;

    const resolved = resolveAutoGenrePreset(
      genres || [],
      eqGenreMappingsRef.current,
      eqCustomPresetsRef.current
    );

    const target =
      resolved ??
      resolveDefaultPresetState(
        eqDefaultPresetRef.current,
        eqDefaultGainsRef.current,
        eqCustomPresetsRef.current
      );

    if (
      gainsMatch(eqGainsRef.current, target.gains) &&
      eqActivePresetRef.current === target.activePreset
    ) {
      return;
    }

    eqGainsRef.current = [...target.gains];
    eqActivePresetRef.current = target.activePreset;
    setEqGains([...target.gains]);
    invokeSetEqualizerGains(target.gains);
    invokeSaveSetting("eq_gains", JSON.stringify(target.gains));
    invokeSaveSetting(ACTIVE_PRESET_SETTING_KEY, target.activePreset);
    emit("equalizer-gains-changed", { gains: target.gains }).catch(() => {});
    emit("equalizer-active-preset-changed", { activePreset: target.activePreset }).catch(() => {});
  }, []);

  const applyAutoGenreEqRef = useRef(applyAutoGenreEq);
  applyAutoGenreEqRef.current = applyAutoGenreEq;

  const lastSelectedPathRef = useRef<string | null>(null);
  const isOpeningTrackRef = useRef<boolean>(false);
  const pendingSeekAfterOpenMsRef = useRef<number | null>(null);
  const [scrollToActiveSignal, setScrollToActiveSignal] = useState<number>(0);

  const handleNextRef = useRef<((isAutoAdvance?: boolean) => void) | null>(null);

  const handleSelectTrack = useCallback((track: Track, isAutoAdvance: boolean = false, startMs: number = 0) => {
    if (mainLockRef.current) return;
    lastSelectedPathRef.current = track.filePath || null;
    const cachedCover =
      !track.coverUrl && track.filePath ? getCachedTrackCover(track.filePath) : undefined;
    const hydratedTrack = cachedCover ? { ...track, coverUrl: cachedCover } : track;
    if (hydratedTrack.filePath && !hydratedTrack.coverUrl) {
      setCoverLoadingPath(hydratedTrack.filePath);
    } else {
      setCoverLoadingPath(null);
    }
    setCurrentTrack(hydratedTrack);
    setCurrentTime(Math.round(startMs / 1000));
    setIsPlaying(true);
    setScrollToActiveSignal((n) => n + 1);
    if (track.filePath) {
      isOpeningTrackRef.current = true;
      pendingSeekAfterOpenMsRef.current = null;
      const selectedPath = track.filePath;
      invokePlayTrack(
        track.filePath,
        startMs,
        Math.round((track.duration || 0) * 1000),
        isAutoAdvance
      )
        .then(() => {
          if (lastSelectedPathRef.current === selectedPath || pendingSeekAfterOpenMsRef.current !== null) {
            const queuedSeekMs = pendingSeekAfterOpenMsRef.current;
            pendingSeekAfterOpenMsRef.current = null;
            isOpeningTrackRef.current = false;
            if (queuedSeekMs !== null) {
              lastSeekTimeRef.current = Date.now();
              invokeSeek(queuedSeekMs);
            }
          } else {
            isOpeningTrackRef.current = false;
          }
        })
        .catch((err: any) => {
          isOpeningTrackRef.current = false;
          pendingSeekAfterOpenMsRef.current = null;
          console.error("invokePlayTrack error:", err);
          setIsPlaying(false);
          const errText = typeof err === "string" ? err : (err?.message || "Не удалось воспроизвести аудиофайл");
          showToast(errText, "error");
          if (isAutoAdvance) {
            setTimeout(() => {
              handleNextRef.current?.(true);
            }, 1500);
          }
        });
    }
    applyAutoGenreEq(track.genres);
    emit("active-track-genre-changed", {
      genre: getPrimaryGenre(track.genres),
    }).catch(() => {});
  }, [applyAutoGenreEq, showToast]);

  const handleSelectTrackRef = useRef(handleSelectTrack);
  handleSelectTrackRef.current = handleSelectTrack;

  const isAdvancingRef = useRef<boolean>(false);
  const lastHandledEndSeqRef = useRef<number>(0);

  const handleTogglePlay = async () => {
    if (mainLockRef.current) return;
    if (!isPlaying) {
      const status = await invokeGetPlaybackStatus();
      if (
        status &&
        status.state === "Paused" &&
        status.active_filepath &&
        status.active_filepath === currentTrack?.filePath
      ) {
        setIsPlaying(true);
        try {
          await invokeResume();
        } catch {
          setIsPlaying(false);
        }
      } else if (currentTrack?.filePath) {
        let startMs = Math.round(currentTime * 1000);
        if ((currentTrack.duration || 0) > 0 && currentTime >= currentTrack.duration - 2) {
          startMs = 0;
          setCurrentTime(0);
        }
        handleSelectTrack(currentTrack, false, startMs);
      } else if (tracks.length > 0) {
        handleSelectTrack(tracks[0], false, 0);
      }
    } else {
      setIsPlaying(false);
      await invokePause();
    }
  };

  const handlePlaylistTrackClick = (track: Track) => {
    if (mainLockRef.current) return;
    const isSameTrack =
      Boolean(currentTrack?.filePath && track.filePath && currentTrack.filePath === track.filePath) ||
      Boolean(currentTrack?.id && track.id && currentTrack.id === track.id);
    if (isSameTrack) {
      if (isPlaying) {
        return;
      }
      void handleTogglePlay();
      return;
    }
    handleSelectTrack(track);
  };

  const lastSeekTimeRef = useRef<number>(0);

  const handleSeek = (seconds: number) => {
    lastSeekTimeRef.current = Date.now();
    setCurrentTime(seconds);
    const ms = Math.max(0, Math.round(seconds * 1000));
    if (isOpeningTrackRef.current) {
      pendingSeekAfterOpenMsRef.current = ms;
    } else {
      invokeSeek(ms);
    }
  };

  const handleVolumeChange = (newVolume: number) => {
    setVolume(newVolume);
    try {
      localStorage.setItem("sf_volume", String(newVolume));
    } catch {}
    invokeSetVolume(newVolume / 100.0);
    invokeSaveSetting("playback_volume", String(newVolume));
  };

  const handleToggleRepeat = () => {
    setRepeatMode((prev) => {
      let next: "off" | "all" | "one" = "all";
      if (prev === "off") next = "all";
      else if (prev === "all") next = "one";
      else if (prev === "one") next = "off";
      try {
        localStorage.setItem("sf_repeat_mode", next);
      } catch {}
      invokeSaveSetting("playback_repeat_mode", next);
      return next;
    });
  };

  const handlePrev = useCallback(() => {
    if (tracks.length === 0) return;
    if (!currentTrack) {
      handleSelectTrack(tracks[0], false);
      return;
    }
    const currentPath = currentTrack.filePath;
    const currentIndex = currentPath ? tracks.findIndex((t) => t.filePath === currentPath) : -1;
    const prevIndex = currentIndex > 0 ? currentIndex - 1 : tracks.length - 1;
    handleSelectTrack(tracks[prevIndex], false);
  }, [tracks, currentTrack, handleSelectTrack]);

  const handleNext = useCallback((isAutoAdvance: boolean = false) => {
    if (tracks.length === 0) return;
    if (!currentTrack) {
      handleSelectTrack(tracks[0], isAutoAdvance);
      return;
    }
    if (isAutoAdvance && repeatMode === "one") {
      handleSelectTrack(currentTrack, true);
      return;
    }
    const currentPath = currentTrack.filePath;
    const currentIndex = currentPath ? tracks.findIndex((t) => t.filePath === currentPath) : -1;
    if (currentIndex >= 0 && currentIndex < tracks.length - 1) {
      handleSelectTrack(tracks[currentIndex + 1], isAutoAdvance);
    } else {
      if (isAutoAdvance && repeatMode === "off") {
        setIsPlaying(false);
        invokePause();
        return;
      }
      handleSelectTrack(tracks[0], isAutoAdvance);
    }
  }, [tracks, currentTrack, handleSelectTrack, repeatMode]);

  handleNextRef.current = handleNext;

  // Live seek-bar position polling & strict active track synchronization from Rust audio engine
  useEffect(() => {
    if (!isPlaying) return;

    let polling = false;
    const interval = setInterval(async () => {
      if (polling) return;
      polling = true;
      try {
        const status = await invokeGetPlaybackStatus();
        if (status) {
          const now = Date.now();
          if (now - lastSeekTimeRef.current > 500) {
            const posSec = status.position_ms / 1000;
            setCurrentTime(posSec);
          }

          // Strictly synchronize currently displayed track with what the audio engine is actually decoding
          if (status.active_filepath) {
            if (lastSelectedPathRef.current && status.active_filepath !== lastSelectedPathRef.current) {
              // Wait until backend catches up with the selected path
            } else {
              lastSelectedPathRef.current = null;
              if (currentTrackRef.current?.filePath !== status.active_filepath) {
                const realPlayingTrack = tracksRef.current.find((t) => t.filePath === status.active_filepath);
                if (realPlayingTrack) {
                  const cachedCover =
                    !realPlayingTrack.coverUrl && realPlayingTrack.filePath
                      ? getCachedTrackCover(realPlayingTrack.filePath)
                      : undefined;
                  setCurrentTrack(cachedCover ? { ...realPlayingTrack, coverUrl: cachedCover } : realPlayingTrack);
                }
              }
            }
          }

          // Auto advance to next track ONLY when track naturally finishes in audio engine
          const endSeq = status.track_end_seq ?? 0;
          const naturalEndDetected =
            (status.is_track_ended ||
              (status.state === "Stopped" &&
                status.duration_ms > 0 &&
                status.position_ms >= status.duration_ms &&
                status.active_filepath === currentTrackRef.current?.filePath)) &&
            endSeq !== lastHandledEndSeqRef.current;

          if (naturalEndDetected && !isAdvancingRef.current) {
            isAdvancingRef.current = true;
            lastHandledEndSeqRef.current = endSeq;
            invokeAcknowledgeTrackEnded(endSeq, status.active_filepath);
            handleNextRef.current?.(true);
            setTimeout(() => {
              isAdvancingRef.current = false;
            }, 800);
          }
        }
      } catch {
        // ignore
      } finally {
        polling = false;
      }
    }, 200);

    return () => clearInterval(interval);
  }, [isPlaying]);

  const handleToggleFavorite = async (trackId?: string, e?: React.MouseEvent) => {
    if (e) e.stopPropagation();
    const targetId = trackId || currentTrack?.id || currentTrack?.filePath;
    if (!targetId) return;

    const targetTrack = tracks.find((t) => t.id === targetId || t.filePath === targetId);
    const targetPath =
      targetTrack?.filePath ||
      (currentTrack && (currentTrack.id === targetId || currentTrack.filePath === targetId)
        ? currentTrack.filePath
        : undefined);

    if (targetPath) {
      invokeToggleFavorite(targetPath);
    }

    setTracks((prevTracks) =>
      prevTracks.map((t) =>
        t.id === targetId || (targetPath && t.filePath === targetPath)
          ? { ...t, isFavorite: !t.isFavorite }
          : t
      )
    );

    if (
      currentTrack &&
      (currentTrack.id === targetId || (targetPath && currentTrack.filePath === targetPath))
    ) {
      setCurrentTrack((prev) => (prev ? { ...prev, isFavorite: !prev.isFavorite } : null));
    }
  };

  // Broadcast accent color changes across all subwindows
  useEffect(() => {
    emit("accent-color-changed", { accentColor: displayedAccentColor }).catch(() => {});
  }, [displayedAccentColor]);

  const handleOpenSettings = () => {
    if (hasUpdateBadge && pendingUpdateVersionRef.current) {
      setHasUpdateBadge(false);
      void invokeDismissUpdateBadge(pendingUpdateVersionRef.current);
    }
    invokeOpenSubwindow("settings-window", "Настройки", "index.html?window=settings&accent=" + encodeURIComponent(displayedAccentColor), 860, 560);
  };

  const handleOpenEqualizer = () => {
    invokeOpenSubwindow("equalizer-window", "Эквалайзер", "index.html?window=equalizer&accent=" + encodeURIComponent(displayedAccentColor), 700, 560);
  };

  const handleOpenTagEditor = async (filePath: string) => {
    try {
      await emit("tag-editor-change-file", { filePath });
    } catch {}
    invokeOpenSubwindow("tag-editor-window", "Редактор тегов", "index.html?window=tag-editor&filepath=" + encodeURIComponent(filePath) + "&accent=" + encodeURIComponent(displayedAccentColor), 820, 660);
  };

  const handleOpenFolderBrowser = () => {
    const activeFolder =
      (currentTrack?.filePath ? currentTrack.filePath.split(/[/\\]/).slice(0, -1).join("\\") : "") ||
      (activePlaylistKind.startsWith("folder:") ? activePlaylistKind.replace("folder:", "") : "");
    const folderQuery = activeFolder ? "&folder=" + encodeURIComponent(activeFolder) : "";
    invokeOpenSubwindow("folder-browser-window", "Обзор папок библиотеки", "index.html?window=folder-browser&accent=" + encodeURIComponent(displayedAccentColor) + folderQuery, 840, 620);
  };

  const handleOpenPlaylists = (trackFilePath?: string) => {
    const trackQuery = trackFilePath ? "&track=" + encodeURIComponent(trackFilePath) : "";
    invokeOpenSubwindow("playlists-window", "Управление плейлистами", "index.html?window=playlists&accent=" + encodeURIComponent(displayedAccentColor) + trackQuery, 880, 600);
  };

  const isMusicDownloaderPlugin = (pl: DiscoveredPluginDto): boolean => {
    const lower = (pl.name || "").toLowerCase();
    if (lower.includes("downloader")) return true;
    const perms = pl.permissions || [];
    return perms.includes("net:http") && (perms.includes("fs:write_library") || perms.includes("player:play"));
  };

  const forceLocalPlaybackStopped = () => {
    isOpeningTrackRef.current = false;
    pendingSeekAfterOpenMsRef.current = null;
    lastSelectedPathRef.current = null;
    setIsPlaying(false);
    setCurrentTime(0);
  };

  const handleOpenPlugin = (pl: DiscoveredPluginDto) => {
    if (isMusicDownloaderPlugin(pl)) {
      forceLocalPlaybackStopped();
    }
    invokeOpenSubwindow(
      `plugin-host-${pl.name}`,
      pl.display_name || pl.name,
      `index.html?window=plugin-host&plugin=${encodeURIComponent(pl.name)}&accent=${encodeURIComponent(displayedAccentColor)}`,
      pl.window_width || 960,
      pl.window_height || 700
    );
  };

  const handleOpenYmDownloader = () => {
    const pl = pluginsList.find((p) => p.name === "ym_downloader" && p.is_enabled && p.has_ui);
    if (pl) {
      handleOpenPlugin(pl);
      return;
    }
    forceLocalPlaybackStopped();
    invokeOpenSubwindow("ym-downloader", "Загрузчик Яндекс Музыка", "index.html?window=ym-downloader&accent=" + encodeURIComponent(displayedAccentColor), 860, 640);
  };

  const handleOpenFlacDownloader = () => {
    forceLocalPlaybackStopped();
    invokeOpenSubwindow("flac-downloader", "Загрузчик музыки FLAC", "index.html?window=flac-downloader&accent=" + encodeURIComponent(displayedAccentColor), 860, 640);
  };

  const handleTabChange = async (tab: SidebarTab) => {
    if (tab === "folder") {
      handleOpenFolderBrowser();
      return;
    }
    if (tab === "downloader") {
      handleOpenSettings();
      return;
    }
    if (tab === "playlists") {
      handleOpenPlaylists();
      return;
    }
    if (tab === "radio") {
      handleFindSimilar();
      return;
    }
    if (tab === "library") {
      invokeOpenSubwindow("library-window", "Библиотека", "index.html?window=library&accent=" + encodeURIComponent(displayedAccentColor), 1300, 800);
      return;
    }

    setActiveTab(tab);
    if (tab === "favorites") {
      setActivePlaylistKind("favorites");
      setPlaylistTitle("Избранное");
      invokeSaveSetting("active_playlist_kind", "favorites");
      invokeSaveSetting("active_playlist_title", "Избранное");
      const loaded = await loadPlaylistTracks("favorites");
      if (loaded && loaded.length > 0) handleSelectTrack(loaded[0]);
    } else if (tab === "top") {
      setActivePlaylistKind("top");
      setPlaylistTitle("Топ треков");
      invokeSaveSetting("active_playlist_kind", "top");
      invokeSaveSetting("active_playlist_title", "Топ треков");
      const loaded = await loadPlaylistTracks("top");
      if (loaded && loaded.length > 0) handleSelectTrack(loaded[0]);
    } else if (tab === "recently_added") {
      setActivePlaylistKind("recently_added");
      setPlaylistTitle("Недавно добавленные");
      invokeSaveSetting("active_playlist_kind", "recently_added");
      invokeSaveSetting("active_playlist_title", "Недавно добавленные");
      const loaded = await loadPlaylistTracks("recently_added");
      if (loaded && loaded.length > 0) handleSelectTrack(loaded[0]);
    }
  };

  const handleSelectPlaylist = async (kind: string, name: string) => {
    setActivePlaylistKind(kind);
    setPlaylistTitle(name);
    invokeSaveSetting("active_playlist_kind", kind);
    invokeSaveSetting("active_playlist_title", name);
    if (kind === "favorites") setActiveTab("favorites");
    else if (kind === "top") setActiveTab("top");
    else if (kind === "recently_added") setActiveTab("recently_added");
    else if (kind === "all") setActiveTab("folder");
    else setActiveTab("playlists");
    const loaded = await loadPlaylistTracks(kind);
    if (loaded && loaded.length > 0) {
      handleSelectTrack(loaded[0]);
    }
  };

  const handleRemoveFromCustomPlaylist = async (track: Track) => {
    if (!activePlaylistKind.startsWith("custom:") || !track.filePath) return;
    const playlistId = activePlaylistKind.slice("custom:".length);
    try {
      await invokeRemoveTrackFromCustomPlaylist(playlistId, track.filePath);
      setTracks((prev) => prev.filter((t) => t.id !== track.id && t.filePath !== track.filePath));
    } catch (err) {
      console.warn("handleRemoveFromCustomPlaylist error:", err);
    }
  };

  const handleFindSimilar = async () => {
    if (!currentTrack?.filePath) return;
    beginLoading();
    try {
      const similar = await invokeGetSimilarTracks(
        currentTrack.filePath,
        maxSimilarTracks,
        similarityPrecision,
        languageFilter
      );
      if (similar && similar.length > 0) {
        setTracks(similar);
        setActiveTab("playlists");
        setActivePlaylistKind("similar");
        setPlaylistTitle(`Похожие на ${currentTrack.title}`);
        invokeSaveSetting("active_playlist_kind", "similar");
        invokeSaveSetting("active_playlist_title", `Похожие на ${currentTrack.title}`);
        invokeSaveSetting("similar_seed_filepath", currentTrack.filePath);
        handleSelectTrack(similar[0]);
      } else {
        showToast("Подходящих похожих треков не найдено (попробуйте снизить точность в настройках)", "info");
      }
    } catch (err) {
      console.warn("handleFindSimilar error:", err);
    } finally {
      endLoading();
    }
  };

  // Folder navigation selection (from the Library Folder Navigator Dialog)
  const handleSelectFolder = async (folderPath: string, folderName: string) => {
    if (folderName === "Вся музыка" || !folderPath) {
      setPlaylistTitle("Вся музыка");
      setActiveTab("folder");
      setActivePlaylistKind("all");
      invokeSaveSetting("active_playlist_kind", "all");
      invokeSaveSetting("active_playlist_title", "Вся музыка");
      const loaded = await loadPlaylistTracks("all");
      if (loaded && loaded.length > 0) handleSelectTrack(loaded[0]);
    } else {
      setPlaylistTitle(`Папка: ${folderName}`);
      setActiveTab("folder");
      const kind = `folder:${folderPath}`;
      setActivePlaylistKind(kind);
      invokeSaveSetting("active_playlist_kind", kind);
      invokeSaveSetting("active_playlist_title", `Папка: ${folderName}`);
      const loaded = await loadPlaylistTracks(kind);
      if (loaded && loaded.length > 0) {
        handleSelectTrack(loaded[0]);
      }
    }
  };

  const handleFirstLaunchCompleted = async () => {
    setIsFirstLaunchOpen(false);
    const loaded = await loadPlaylistTracks("recently_added");
    if (loaded && loaded.length > 0) {
      handleSelectTrack(loaded[0]);
    }
  };

  const handleShowArtistTracks = async (artist: string) => {
    if (!artist) return;
    setPlaylistTitle(`Исполнитель: ${artist}`);
    setActiveTab("playlists");
    const kind = `artist:${artist}`;
    setActivePlaylistKind(kind);
    invokeSaveSetting("active_playlist_kind", kind);
    invokeSaveSetting("active_playlist_title", `Исполнитель: ${artist}`);
    const loaded = await loadPlaylistTracks(kind);
    if (loaded && loaded.length > 0) {
      handleSelectTrack(loaded[0]);
    }
  };

  const handleShowArtistTracksRef = useRef(handleShowArtistTracks);
  handleShowArtistTracksRef.current = handleShowArtistTracks;

  const handleShowGenreTracks = async (genre: string) => {
    if (!genre) return;
    setPlaylistTitle(`Жанр: ${genre}`);
    setActiveTab("playlists");
    const kind = `genre:${genre}`;
    setActivePlaylistKind(kind);
    invokeSaveSetting("active_playlist_kind", kind);
    invokeSaveSetting("active_playlist_title", `Жанр: ${genre}`);
    const loaded = await loadPlaylistTracks(kind);
    if (loaded && loaded.length > 0) {
      handleSelectTrack(loaded[0]);
    }
  };

  const handleShowGenreTracksRef = useRef(handleShowGenreTracks);
  handleShowGenreTracksRef.current = handleShowGenreTracks;

  const handleOpenTagEditorRef = useRef(handleOpenTagEditor);
  handleOpenTagEditorRef.current = handleOpenTagEditor;

  const handleSelectPlaylistRef = useRef(handleSelectPlaylist);
  handleSelectPlaylistRef.current = handleSelectPlaylist;

  const handleSelectFolderRef = useRef(handleSelectFolder);
  handleSelectFolderRef.current = handleSelectFolder;

  const loadPlaylistTracksRef = useRef(loadPlaylistTracks);
  loadPlaylistTracksRef.current = loadPlaylistTracks;

  // Listen to library window events (registered once on mount)
  useEffect(() => {
    let unlistenLibTrack: (() => void) | undefined;
    let unlistenLibArtist: (() => void) | undefined;
    let unlistenLibGenre: (() => void) | undefined;
    let unlistenLibEditTags: (() => void) | undefined;
    let lastEditTagsTime = 0;

    (async () => {
      try {
        unlistenLibTrack = await listen<{
          filepath: string;
          title: string;
          artist: string;
          album: string;
          duration?: number;
        }>(
          "library-play-track",
          async (e) => {
            if (e.payload?.filepath) {
              const dbTrack = await invokeGetTrackByFilepath(e.payload.filepath);
              const fallbackDur = Math.max(0, Number(e.payload.duration) || 0);
              const mins = Math.floor(fallbackDur / 60);
              const secs = Math.floor(fallbackDur % 60);
              const singleTrack: Track = dbTrack || {
                id: e.payload.filepath,
                title: e.payload.title || "Трек",
                artist: e.payload.artist || "Неизвестный исполнитель",
                album: e.payload.album || "",
                duration: fallbackDur,
                formattedDuration: `${mins}:${secs.toString().padStart(2, "0")}`,
                coverUrl: "",
                isLossless: false,
                genres: [],
                isFavorite: false,
                filePath: e.payload.filepath,
              };
              setTracks([singleTrack]);
              setActivePlaylistKind("single");
              setPlaylistTitle(singleTrack.title);
              handleSelectTrackRef.current(singleTrack);
            }
          }
        );

        unlistenLibArtist = await listen<{ artist: string }>("library-play-artist", (e) => {
          if (e.payload?.artist) {
            handleShowArtistTracksRef.current(e.payload.artist);
          }
        });

        unlistenLibGenre = await listen<{ genre: string }>("library-play-genre", (e) => {
          if (e.payload?.genre) {
            handleShowGenreTracksRef.current(e.payload.genre);
          }
        });

        unlistenLibEditTags = await listen<{ filepath: string }>("library-edit-tags", (e) => {
          const now = Date.now();
          if (now - lastEditTagsTime < 600) return;
          lastEditTagsTime = now;
          if (e.payload?.filepath) {
            handleOpenTagEditorRef.current(e.payload.filepath);
          }
        });
      } catch (err) {
        console.warn("Library events listen error:", err);
      }
    })();

    return () => {
      if (unlistenLibTrack) unlistenLibTrack();
      if (unlistenLibArtist) unlistenLibArtist();
      if (unlistenLibGenre) unlistenLibGenre();
      if (unlistenLibEditTags) unlistenLibEditTags();
    };
  }, []);

  const handleTrackDeleted = (trackId: string) => {
    const idx = tracks.findIndex((t) => t.id === trackId);
    const nextTracks = tracks.filter((t) => t.id !== trackId);
    tracksRef.current = nextTracks;
    setTracks(nextTracks);
    if (currentTrack?.id === trackId && nextTracks.length > 0) {
      const nextIdx = idx >= 0 ? idx % nextTracks.length : 0;
      handleSelectTrack(nextTracks[nextIdx], true);
    }
  };

  const handleTrackDeletedByPath = (filePath: string) => {
    const currentTracks = tracksRef.current;
    const idx = currentTracks.findIndex((t) => t.filePath === filePath);
    const nextTracks = currentTracks.filter((t) => t.filePath !== filePath);
    tracksRef.current = nextTracks;
    setTracks(nextTracks);
    if (currentTrackRef.current?.filePath === filePath && nextTracks.length > 0) {
      const nextIdx = idx >= 0 ? idx % nextTracks.length : 0;
      handleSelectTrackRef.current(nextTracks[nextIdx], true);
    }
  };

  const handleTrackMoved = (oldPath: string, newPath: string) => {
    setTracks((prev) =>
      prev.map((t) => (t.filePath === oldPath ? { ...t, filePath: newPath } : t))
    );
    if (currentTrackRef.current?.filePath === oldPath) {
      setCurrentTrack((prev) => (prev ? { ...prev, filePath: newPath } : null));
    }
    setTagEditorFilePath((prev) => (prev === oldPath ? newPath : prev));
  };

  const handleTagSaved = (updatedTags: any) => {
    const parsedGenres = updatedTags.genre ? parseGenreList(updatedTags.genre) : undefined;
    const formattedCover = updatedTags.cover_base64
      ? (updatedTags.cover_base64.startsWith("data:")
          ? updatedTags.cover_base64
          : `data:image/jpeg;base64,${updatedTags.cover_base64}`)
      : undefined;

    setTracks((prev) =>
      prev.map((t) => {
        if (t.filePath === tagEditorFilePath) {
          return {
            ...t,
            title: updatedTags.title || t.title,
            artist: updatedTags.artist || t.artist,
            album: updatedTags.album || t.album,
            genres: parsedGenres && parsedGenres.length > 0 ? parsedGenres : t.genres,
            coverUrl: formattedCover || t.coverUrl,
          };
        }
        return t;
      })
    );

    if (currentTrack && currentTrack.filePath === tagEditorFilePath) {
      setCurrentTrack((prev) =>
        prev
          ? {
              ...prev,
              title: updatedTags.title || prev.title,
              artist: updatedTags.artist || prev.artist,
              album: updatedTags.album || prev.album,
              genres: parsedGenres && parsedGenres.length > 0 ? parsedGenres : prev.genres,
              coverUrl: formattedCover || prev.coverUrl,
            }
          : null
      );
    }
  };

  // Listen for events from independent subwindows (registered once on mount)
  useEffect(() => {
    let unlistenFolder: (() => void) | undefined;
    let unlistenPlaylist: (() => void) | undefined;
    let unlistenSettings: (() => void) | undefined;
    let unlistenTracks: (() => void) | undefined;
    let unlistenDeleted: (() => void) | undefined;
    let unlistenMoved: (() => void) | undefined;
    let unlistenEqGains: (() => void) | undefined;
    let unlistenEqEnabled: (() => void) | undefined;
    let unlistenEqAutoGenre: (() => void) | undefined;
    let unlistenEqActivePreset: (() => void) | undefined;
    let unlistenEqDefaultPreset: (() => void) | undefined;
    let unlistenEqCustomPresets: (() => void) | undefined;
    let unlistenEqGenreMappings: (() => void) | undefined;
    let unlistenPlaylistChanged: (() => void) | undefined;
    let unlistenPlaylistRenamed: (() => void) | undefined;
    let unlistenPlaylistDeleted: (() => void) | undefined;
    let unlistenFavUpdated: (() => void) | undefined;

    (async () => {
      try {
        unlistenFolder = await listen<{ folderPath: string; folderName: string }>(
          "select-folder",
          (e) => {
            handleSelectFolderRef.current(e.payload.folderPath, e.payload.folderName);
          }
        );

        unlistenPlaylist = await listen<{ kind?: string; playlistId?: string; name?: string; playlistName?: string }>(
          "select-playlist",
          (e) => {
            const k = e.payload.kind || e.payload.playlistId;
            const n = e.payload.name || e.payload.playlistName || "Плейлист";
            if (k) {
              handleSelectPlaylistRef.current(k, n);
            }
          }
        );

        unlistenSettings = await listen<{ key: string; value: string }>(
          "settings-changed",
          (e) => {
            if (e.payload.key === "ui_theme") {
              applyThemeToDocument(e.payload.value);
              setCurrentThemeId(normalizeThemeId(e.payload.value));
            } else if (e.payload.key === "accent_color") {
              setAccentColor(e.payload.value);
            } else if (e.payload.key === "dynamic_accent_color" || e.payload.key === "dynamic_color") {
              setDynamicColorEnabled(e.payload.value === "true" || e.payload.value === "1");
            } else if (e.payload.key === "soften_accent_color") {
              setSoftenAccentMode(normalizeSoftenMode(e.payload.value));
            } else if (e.payload.key === "playlist_display_mode") {
              setPlaylistDisplayMode(e.payload.value as "artist_top" | "title_top");
            } else if (e.payload.key === "show_bitrate_badge") {
              setShowBitrateBadge(e.payload.value === "true" || e.payload.value === "1");
            } else if (e.payload.key === "mini_widget_on_minimize") {
              setMiniWidgetOnMinimize(e.payload.value === "true" || e.payload.value === "1");
            } else if (e.payload.key === "max_similar_tracks") {
              const mst = parseInt(e.payload.value, 10);
              if (!isNaN(mst)) setMaxSimilarTracks(mst);
            } else if (e.payload.key === "similarity_precision") {
              const sp = parseInt(e.payload.value, 10);
              if (!isNaN(sp)) setSimilarityPrecision(sp);
            } else if (e.payload.key === "language_filter") {
              setLanguageFilter(e.payload.value || "off");
            }
          }
        );

        unlistenTracks = await listen<{ filePath?: string; updatedTags?: any }>("tracks-updated", async (e) => {
          const editedPath = e.payload?.filePath;
          if (editedPath) {
            try {
              const tagsData = e.payload?.updatedTags || (await invokeGetTrackTags(editedPath));
              const freshCover =
                (tagsData?.cover_base64
                  ? (tagsData.cover_base64.startsWith("data:")
                      ? tagsData.cover_base64
                      : `data:image/jpeg;base64,${tagsData.cover_base64}`)
                  : null) || (await invokeGetTrackCover(editedPath));
              const parsedGenres = tagsData?.genre ? parseGenreList(tagsData.genre) : undefined;

              setTracks((prev) =>
                prev.map((t) => {
                  if (t.filePath === editedPath) {
                    return {
                      ...t,
                      title: tagsData?.title || t.title,
                      artist: tagsData?.artist || t.artist,
                      album: tagsData?.album || t.album,
                      genres: parsedGenres && parsedGenres.length > 0 ? parsedGenres : t.genres,
                      coverUrl: freshCover || t.coverUrl,
                    };
                  }
                  return t;
                })
              );

              setCurrentTrack((prev) => {
                if (prev && prev.filePath === editedPath) {
                  return {
                    ...prev,
                    title: tagsData?.title || prev.title,
                    artist: tagsData?.artist || prev.artist,
                    album: tagsData?.album || prev.album,
                    genres: parsedGenres && parsedGenres.length > 0 ? parsedGenres : prev.genres,
                    coverUrl: freshCover || prev.coverUrl,
                  };
                }
                return prev;
              });
            } catch (err) {
              console.warn("Failed to update track in-place:", err);
            }
          } else {
            await loadPlaylistTracksRef.current(activePlaylistKindRef.current);
          }
        });

        unlistenDeleted = await listen<{ filePath: string }>(
          "track-deleted",
          (e) => {
            handleTrackDeletedByPath(e.payload.filePath);
          }
        );

        unlistenMoved = await listen<{ oldPath: string; newPath: string }>(
          "track-moved",
          (e) => {
            handleTrackMoved(e.payload.oldPath, e.payload.newPath);
          }
        );

        unlistenEqGains = await listen<{ gains: number[] }>("equalizer-gains-changed", (e) => {
          if (Array.isArray(e.payload?.gains) && e.payload.gains.length === 10) {
            eqGainsRef.current = [...e.payload.gains];
            setEqGains(e.payload.gains);
          }
        });

        unlistenEqActivePreset = await listen<{ activePreset: EqActivePresetId }>(
          "equalizer-active-preset-changed",
          (e) => {
            if (e.payload?.activePreset) {
              eqActivePresetRef.current = e.payload.activePreset;
            }
          }
        );

        unlistenEqDefaultPreset = await listen<{
          defaultPreset: EqActivePresetId;
          defaultGains?: number[];
        }>("equalizer-default-preset-changed", (e) => {
          if (e.payload?.defaultPreset) {
            eqDefaultPresetRef.current = e.payload.defaultPreset;
          }
          if (Array.isArray(e.payload?.defaultGains) && e.payload.defaultGains.length === 10) {
            eqDefaultGainsRef.current = [...e.payload.defaultGains];
          }
          if (isAutoGenreRef.current && currentTrackRef.current) {
            const hasMapping =
              resolveAutoGenrePreset(
                currentTrackRef.current.genres || [],
                eqGenreMappingsRef.current,
                eqCustomPresetsRef.current
              ) !== null;
            if (!hasMapping) {
              applyAutoGenreEqRef.current(currentTrackRef.current.genres);
            }
          }
        });

        unlistenEqEnabled = await listen<{ enabled: boolean }>("equalizer-enabled-changed", (e) => {
          if (e.payload?.enabled !== undefined) {
            setIsEqEnabled(e.payload.enabled);
          }
        });

        unlistenEqAutoGenre = await listen<{ autoGenre: boolean }>("equalizer-auto-genre-changed", (e) => {
          if (e.payload?.autoGenre !== undefined) {
            isAutoGenreRef.current = e.payload.autoGenre;
            setIsAutoGenre(e.payload.autoGenre);
            if (e.payload.autoGenre && currentTrackRef.current) {
              applyAutoGenreEqRef.current(currentTrackRef.current.genres);
            }
          }
        });

        unlistenEqCustomPresets = await listen<{ presets: CustomEqPreset[] }>(
          "equalizer-custom-presets-changed",
          (e) => {
            if (Array.isArray(e.payload?.presets)) {
              eqCustomPresetsRef.current = e.payload.presets;
              if (eqDefaultPresetRef.current.startsWith("custom:")) {
                const name = eqDefaultPresetRef.current.slice("custom:".length);
                const stillExists = e.payload.presets.some(
                  (p) => p.name.toLowerCase() === name.toLowerCase()
                );
                if (!stillExists) {
                  eqDefaultPresetRef.current = "unsaved";
                }
              }
            }
          }
        );

        unlistenEqGenreMappings = await listen<{ mappings: GenreEqMapping[] }>(
          "equalizer-genre-mappings-changed",
          (e) => {
            if (Array.isArray(e.payload?.mappings)) {
              eqGenreMappingsRef.current = e.payload.mappings;
              if (isAutoGenreRef.current && currentTrackRef.current) {
                applyAutoGenreEqRef.current(currentTrackRef.current.genres);
              }
            }
          }
        );

        unlistenPlaylistChanged = await listen<{ playlistId?: string }>("playlist-tracks-changed", async (e) => {
          const pid = e.payload?.playlistId;
          if (pid && activePlaylistKindRef.current === `custom:${pid}`) {
            await loadPlaylistTracksRef.current(activePlaylistKindRef.current);
          }
        });

        unlistenPlaylistRenamed = await listen<{ id?: string; name?: string }>("playlist-renamed", (e) => {
          const pid = e.payload?.id;
          const newName = e.payload?.name;
          if (pid && newName && activePlaylistKindRef.current === `custom:${pid}`) {
            setPlaylistTitle(newName);
            invokeSaveSetting("active_playlist_title", newName);
          }
        });

        unlistenPlaylistDeleted = await listen<{ id?: string }>("playlist-deleted", async (e) => {
          const pid = e.payload?.id;
          if (pid && activePlaylistKindRef.current === `custom:${pid}`) {
            await handleSelectPlaylistRef.current("recently_added", "Недавно добавленные");
          }
        });

        unlistenFavUpdated = await listen<{ filePath?: string; isFavorite?: boolean }>("favorite-updated", async (e) => {
          const fp = e.payload?.filePath;
          const fav = e.payload?.isFavorite;
          if (fp !== undefined && fav !== undefined) {
            setTracks((prev) => prev.map((t) => (t.filePath === fp ? { ...t, isFavorite: fav } : t)));
            setCurrentTrack((prev) => (prev && prev.filePath === fp ? { ...prev, isFavorite: fav } : prev));
            if (activePlaylistKindRef.current === "favorites") {
              await loadPlaylistTracksRef.current("favorites");
            }
          }
        });
      } catch (err) {
        console.warn("Subwindow event listeners error:", err);
      }
    })();

    return () => {
      if (unlistenFolder) unlistenFolder();
      if (unlistenPlaylist) unlistenPlaylist();
      if (unlistenSettings) unlistenSettings();
      if (unlistenTracks) unlistenTracks();
      if (unlistenDeleted) unlistenDeleted();
      if (unlistenMoved) unlistenMoved();
      if (unlistenEqGains) unlistenEqGains();
      if (unlistenEqActivePreset) unlistenEqActivePreset();
      if (unlistenEqDefaultPreset) unlistenEqDefaultPreset();
      if (unlistenEqEnabled) unlistenEqEnabled();
      if (unlistenEqAutoGenre) unlistenEqAutoGenre();
      if (unlistenEqCustomPresets) unlistenEqCustomPresets();
      if (unlistenEqGenreMappings) unlistenEqGenreMappings();
      if (unlistenPlaylistChanged) unlistenPlaylistChanged();
      if (unlistenPlaylistRenamed) unlistenPlaylistRenamed();
      if (unlistenPlaylistDeleted) unlistenPlaylistDeleted();
      if (unlistenFavUpdated) unlistenFavUpdated();
    };
  }, []);

  // Refs for Web Remote control events
  const isPlayingRef = useRef(isPlaying);
  isPlayingRef.current = isPlaying;
  const handleTogglePlayRef = useRef(handleTogglePlay);
  handleTogglePlayRef.current = handleTogglePlay;
  const handlePrevRef = useRef(handlePrev);
  handlePrevRef.current = handlePrev;
  const handleTabChangeRef = useRef(handleTabChange);
  handleTabChangeRef.current = handleTabChange;
  const handleFindSimilarRef = useRef(handleFindSimilar);
  handleFindSimilarRef.current = handleFindSimilar;

  // Sync playlist snapshot to Rust WebServerState
  useEffect(() => {
    const mapped = tracks.map((t) => ({
      filepath: t.filePath || "",
      title: t.title || "",
      artist: t.artist || "",
      album: t.album || "",
      duration: t.duration || 0,
      genre: (t.genres || []).join("; "),
      bitrate: t.bitrate ?? null,
      is_favorite: !!t.isFavorite,
    }));
    invokeSyncWebServerState({ playlist: mapped });
  }, [tracks]);

  // Sync metadata snapshot to Rust WebServerState
  useEffect(() => {
    const idx = currentTrack?.filePath
      ? tracks.findIndex((t) => t.filePath === currentTrack.filePath)
      : -1;
    invokeSyncWebServerState({
      playlist_title: playlistTitle,
      sort_mode: sortMode,
      repeat_mode: repeatMode,
      accent_color: displayedAccentColor,
      current_index: idx,
    });
  }, [playlistTitle, sortMode, repeatMode, displayedAccentColor, currentTrack?.filePath, tracks]);

  // Listen to Web Server remote control commands from mobile app / browser UI
  useEffect(() => {
    const unlisteners: Array<() => void> = [];
    (async () => {
      try {
        unlisteners.push(
          await listen("web-remote-play", () => {
            if (!isPlayingRef.current) {
              handleTogglePlayRef.current();
            }
          })
        );
        unlisteners.push(
          await listen<{ action: string; positionMs?: number }>("smtc-control", (e) => {
            const action = e.payload?.action;
            if (action === "play") {
              if (!isPlayingRef.current) {
                handleTogglePlayRef.current();
              }
            } else if (action === "sync_play") {
              setIsPlaying(true);
            } else if (action === "pause") {
              setIsPlaying(false);
            } else if (action === "next") {
              handleNextRef.current?.(false);
            } else if (action === "prev") {
              handlePrevRef.current();
            } else if (action === "seek" && typeof e.payload?.positionMs === "number") {
              lastSeekTimeRef.current = Date.now();
              setCurrentTime(e.payload.positionMs / 1000);
            }
          })
        );
        unlisteners.push(
          await listen("web-remote-pause", () => {
            setIsPlaying(false);
          })
        );
        unlisteners.push(
          await listen("web-remote-next", () => {
            handleNextRef.current?.(false);
          })
        );
        unlisteners.push(
          await listen("web-remote-prev", () => {
            handlePrevRef.current();
          })
        );
        unlisteners.push(
          await listen<{ volume: number }>("web-remote-volume", (e) => {
            if (typeof e.payload?.volume === "number") {
              const v = Math.round(e.payload.volume * 100);
              setVolume(v);
              try {
                localStorage.setItem("sf_volume", String(v));
              } catch {}
            }
          })
        );
        unlisteners.push(
          await listen<{ positionMs: number }>("web-remote-seek", (e) => {
            if (typeof e.payload?.positionMs === "number") {
              lastSeekTimeRef.current = Date.now();
              setCurrentTime(e.payload.positionMs / 1000);
            }
          })
        );
        unlisteners.push(
          await listen<{ index: number }>("web-remote-play-track", (e) => {
            const idx = e.payload?.index;
            if (typeof idx === "number" && idx >= 0 && idx < tracksRef.current.length) {
              handleSelectTrackRef.current(tracksRef.current[idx], false);
            }
          })
        );
        unlisteners.push(
          await listen<{ path: string }>("web-remote-play-folder", async (e) => {
            const folderPath = e.payload?.path;
            if (!folderPath) return;
            const root = await invokeGetLibraryFolder();
            const norm = (s: string) => s.replace(/[/\\]+/g, "/").replace(/\/+$/, "").toLowerCase();
            if (root && norm(folderPath) === norm(root)) {
              handleSelectFolderRef.current(folderPath, "Вся музыка");
            } else {
              const name = folderPath.replace(/\\/g, "/").split("/").filter(Boolean).pop() || folderPath;
              handleSelectFolderRef.current(folderPath, name);
            }
          })
        );
        unlisteners.push(
          await listen<{ filepath: string; isFavorite: boolean }>("web-remote-toggle-favorite", (e) => {
            const { filepath, isFavorite } = e.payload || {};
            if (!filepath) return;
            setTracks((prev) =>
              prev.map((t) => (t.filePath === filepath ? { ...t, isFavorite } : t))
            );
            setCurrentTrack((prev) =>
              prev && prev.filePath === filepath ? { ...prev, isFavorite } : prev
            );
          })
        );
        unlisteners.push(
          await listen<{ repeatMode: string }>("web-remote-toggle-repeat", (e) => {
            const next = e.payload?.repeatMode;
            if (next === "off" || next === "all" || next === "one") {
              setRepeatMode(next);
              try {
                localStorage.setItem("sf_repeat_mode", next);
              } catch {}
              invokeSaveSetting("playback_repeat_mode", next);
            }
          })
        );
        unlisteners.push(
          await listen("web-remote-play-favorites", () => {
            handleTabChangeRef.current("favorites");
          })
        );
        unlisteners.push(
          await listen("web-remote-play-top", () => {
            handleTabChangeRef.current("top");
          })
        );
        unlisteners.push(
          await listen("web-remote-play-similar", () => {
            handleFindSimilarRef.current();
          })
        );
        unlisteners.push(
          await listen("web-remote-play-artist", () => {
            const art = currentTrackRef.current?.artist;
            if (art) {
              handleShowArtistTracksRef.current(art);
            }
          })
        );
        unlisteners.push(
          await listen("mini-widget-play-pause", () => {
            handleTogglePlayRef.current();
          })
        );
        unlisteners.push(
          await listen("mini-widget-next", () => {
            handleNextRef.current?.(false);
          })
        );
        unlisteners.push(
          await listen("mini-widget-prev", () => {
            handlePrevRef.current();
          })
        );
      } catch (err) {
        console.warn("Web remote listener error:", err);
      }
    })();

    return () => {
      unlisteners.forEach((fn) => fn());
    };
  }, []);

  // Sync main window lock state and forced playback stop when a music downloader plugin opens/closes
  useEffect(() => {
    let unlistenForcedStop: (() => void) | undefined;
    let unlistenLockChanged: (() => void) | undefined;

    invokeGetMainWindowLockState().then((st) => {
      if (st?.locked) {
        setMainLockState({
          locked: true,
          pluginLabel: st.plugin_label,
          pluginTitle: st.plugin_title,
        });
        isOpeningTrackRef.current = false;
        pendingSeekAfterOpenMsRef.current = null;
        lastSelectedPathRef.current = null;
        setIsPlaying(false);
        setCurrentTime(0);
      }
    });

    (async () => {
      try {
        unlistenForcedStop = await listen("main-playback-forced-stop", () => {
          isOpeningTrackRef.current = false;
          pendingSeekAfterOpenMsRef.current = null;
          lastSelectedPathRef.current = null;
          setIsPlaying(false);
          setCurrentTime(0);
        });

        unlistenLockChanged = await listen<MainWindowLockState>("main-window-lock-changed", (e) => {
          const locked = Boolean(e.payload?.locked);
          setMainLockState({
            locked,
            pluginLabel: e.payload?.plugin_label,
            pluginTitle: e.payload?.plugin_title,
          });
          if (locked) {
            isOpeningTrackRef.current = false;
            pendingSeekAfterOpenMsRef.current = null;
            lastSelectedPathRef.current = null;
            setIsPlaying(false);
            setCurrentTime(0);
          }
        });
      } catch (err) {
        console.warn("Main window lock listener error:", err);
      }
    })();

    return () => {
      if (unlistenForcedStop) unlistenForcedStop();
      if (unlistenLockChanged) unlistenLockChanged();
    };
  }, []);

  // Sync live track, playback state, and accent color to Mini Player Widget overlay
  useEffect(() => {
    emit("mini-widget-sync", {
      artist: currentTrack?.artist || "Unknown Artist",
      title: currentTrack?.title || "No Track",
      isPlaying,
      accentColor: displayedAccentColor,
    }).catch(() => {});
  }, [currentTrack?.artist, currentTrack?.title, isPlaying, displayedAccentColor]);

  const activeVisPlugin = pluginsList.find(
    (p) => p.is_enabled && p.has_ui && p.mount_slot === "transport-visualization"
  );
  const visSlotNode = activeVisPlugin ? (
    <EmbeddedPluginSlot
      key={`${activeVisPlugin.name}:${activeVisPlugin.version}`}
      pluginName={activeVisPlugin.name}
      mountSlot="transport-visualization"
    />
  ) : undefined;

  return (
    <div
      className={`player-window ${mainLockState.locked ? "is-locked" : ""}`}
      data-playing={isPlaying ? "true" : "false"}
    >
      {windowCoverBase && (
        <div
          className="window-cover-ambient window-cover-ambient-base"
          style={{ backgroundImage: `url(${windowCoverBase})` }}
          aria-hidden="true"
        />
      )}
      {windowCoverIncoming && (
        <div
          className={`window-cover-ambient window-cover-ambient-incoming ${windowCoverFading ? "fading-in" : ""}`}
          style={{ backgroundImage: `url(${windowCoverIncoming})` }}
          aria-hidden="true"
        />
      )}
      {/* 1. Custom Frameless Title Bar */}
      <TitleBar
        playlistName={playlistTitle}
        trackCount={tracks.length}
        sortMode={sortMode}
        onSortModeChange={handleSortModeChange}
        miniWidgetOnMinimize={miniWidgetOnMinimize}
        syncNotice={titleBarSyncNotice}
        onDismissSyncNotice={dismissTitleBarSyncNotice}
      />

      {/* 2. Middle Main Body: Sidebar + NowPlaying Column + Virtualized Playlist */}
      <main className="player-body">
        <Sidebar
          activeTab={activeTab}
          onTabChange={handleTabChange}
          enabledPlugins={enabledPlugins}
          pluginsList={pluginsList}
          onOpenPlugin={handleOpenPlugin}
          onOpenYmDownloader={handleOpenYmDownloader}
          onOpenFlacDownloader={handleOpenFlacDownloader}
          onOpenEqualizer={handleOpenEqualizer}
          isEqEnabled={isEqEnabled}
          onOpenSettings={handleOpenSettings}
          hasUpdateBadge={hasUpdateBadge}
        />
        <NowPlaying
          track={currentTrack}
          isCoverLoading={
            Boolean(currentTrack?.filePath && !currentTrack?.coverUrl && coverLoadingPath === currentTrack.filePath)
          }
          onAccentExtracted={handleAccentExtracted}
          onCoverClick={() => setScrollToActiveSignal((n) => n + 1)}
          isFavorite={currentTrack?.isFavorite || false}
          onToggleFavorite={() => handleToggleFavorite()}
          visualizationSlot={currentThemeId === "monochrome-noir" ? visSlotNode : undefined}
        />
        <Playlist
          tracks={tracks}
          currentTrackId={currentTrack?.id}
          onSelectTrack={handlePlaylistTrackClick}
          onToggleFavorite={(id, e) => handleToggleFavorite(id, e)}
          onTrackDeleted={handleTrackDeleted}
          onOpenTagEditor={handleOpenTagEditor}
          onAddToPlaylist={(filePath) => {
            setTrackToAddToPlaylist(filePath);
            setIsPlaylistsModalOpen(true);
          }}
          canRemoveFromPlaylist={activePlaylistKind.startsWith("custom:")}
          onRemoveFromPlaylist={handleRemoveFromCustomPlaylist}
          onShowArtistTracks={handleShowArtistTracks}
          playlistDisplayMode={playlistDisplayMode}
          showBitrateBadge={showBitrateBadge}
          scrollToActiveSignal={scrollToActiveSignal}
        />
      </main>

      {/* 3. Full-width Bottom Controls Bar */}
      <Controls
        currentTime={currentTime}
        duration={currentTrack?.duration || 0}
        isPlaying={isPlaying}
        volume={volume}
        repeatMode={repeatMode}
        isFavorite={currentTrack?.isFavorite || false}
        onSeek={handleSeek}
        onTogglePlay={handleTogglePlay}
        onPrev={handlePrev}
        onNext={() => handleNext(false)}
        onToggleRepeat={handleToggleRepeat}
        onVolumeChange={handleVolumeChange}
        onToggleFavorite={() => handleToggleFavorite()}
        onOpenSettings={handleOpenSettings}
        onFindSimilar={handleFindSimilar}
        hasUpdateBadge={hasUpdateBadge}
        visualizationSlot={currentThemeId === "monochrome-noir" ? undefined : visSlotNode}
      />

      <button
        type="button"
        className="forest-corner-settings-btn"
        onClick={handleOpenSettings}
        aria-label={hasUpdateBadge ? "Настройки (доступно обновление)" : "Настройки"}
        title={hasUpdateBadge ? "Настройки • Доступно обновление" : "Настройки"}
      >
        <SettingsIcon size={20} color="currentColor" />
        {hasUpdateBadge && <span className="settings-update-dot" aria-hidden="true" />}
      </button>

      {/* 4. Modal 10-Band Equalizer */}
      <EqualizerModal
        isOpen={isEqModalOpen}
        onClose={() => setIsEqModalOpen(false)}
        gains={eqGains}
        isEnabled={isEqEnabled}
        isAutoGenre={isAutoGenre}
        currentGenre={getPrimaryGenre(currentTrack?.genres)}
        onGainsChange={(g) => {
          setEqGains(g);
          invokeSetEqualizerGains(g);
          invokeSaveSetting("eq_gains", JSON.stringify(g));
        }}
        onToggleEnabled={(en) => {
          setIsEqEnabled(en);
          invokeSetEqualizerEnabled(en);
        }}
        onToggleAutoGenre={(en) => {
          isAutoGenreRef.current = en;
          setIsAutoGenre(en);
          invokeSaveSetting("eq_auto_genre", String(en));
          if (en && currentTrack) {
            applyAutoGenreEq(currentTrack.genres);
          }
        }}
      />

      {/* 5. Library Folder Navigator (matching original screenshot) */}
      <FolderBrowserModal
        isOpen={isFolderModalOpen}
        onClose={() => setIsFolderModalOpen(false)}
        onSelectFolder={handleSelectFolder}
        initialFolderPath={
          (currentTrack?.filePath ? currentTrack.filePath.split(/[/\\]/).slice(0, -1).join("\\") : "") ||
          (activePlaylistKind.startsWith("folder:") ? activePlaylistKind.replace("folder:", "") : "")
        }
      />

      {/* 6. First-Launch Setup Modal (clean, annotation, no templates) */}
      <FirstLaunchModal
        isOpen={isFirstLaunchOpen}
        onCompleted={handleFirstLaunchCompleted}
      />

      {/* 7. Modal Tag Editor */}
      <TagEditorModal
        isOpen={!!tagEditorFilePath}
        filePath={tagEditorFilePath || ""}
        onClose={() => setTagEditorFilePath(null)}
        onSaved={handleTagSaved}
        onDeleted={handleTrackDeletedByPath}
        onMoved={handleTrackMoved}
      />

      {/* 8. Modal Playlists Manager */}
      <PlaylistsModal
        isOpen={isPlaylistsModalOpen}
        activePlaylistId={activePlaylistKind}
        trackToAddToPlaylist={trackToAddToPlaylist}
        onClose={() => {
          setIsPlaylistsModalOpen(false);
          setTrackToAddToPlaylist(null);
        }}
        onSelectPlaylist={handleSelectPlaylist}
      />

      {/* 9. Full Settings Dialog (Main, Appearance, Plugins, System, About) */}
      <SettingsModal
        isOpen={isSettingsModalOpen}
        onClose={() => setIsSettingsModalOpen(false)}
        accentColor={accentColor}
        onAccentColorChange={(col) => {
          setAccentColor(col);
          invokeSaveSetting("accent_color", col);
          if (!dynamicColorEnabled) {
            applyAccentColor(col);
          }
        }}
        dynamicColorEnabled={dynamicColorEnabled}
        onToggleDynamicColor={(en) => {
          setDynamicColorEnabled(en);
          invokeSaveSetting("dynamic_accent_color", String(en));
        }}
        softenAccentMode={softenAccentMode}
        onChangeSoftenAccentMode={(mode) => {
          setSoftenAccentMode(mode);
          invokeSaveSetting("soften_accent_color", mode);
        }}
        onOpenFolderScanner={(folder) => {
          if (folder && folder.trim()) {
            invokeStartBackgroundScan(folder, false).catch((err) => {
              showToast(`Ошибка сканирования: ${err}`, "error");
            });
          } else {
            setIsSettingsModalOpen(false);
            setIsFirstLaunchOpen(true);
          }
        }}
        playlistDisplayMode={playlistDisplayMode}
        onChangePlaylistDisplayMode={(mode) => {
          setPlaylistDisplayMode(mode);
          invokeSaveSetting("playlist_display_mode", mode);
        }}
        showBitrateBadge={showBitrateBadge}
        onToggleShowBitrateBadge={(show) => {
          setShowBitrateBadge(show);
          invokeSaveSetting("show_bitrate_badge", String(show));
        }}
      />

      {/* Global Notification Toast */}
      {toast && (
        <div className={`app-global-toast ${toast.type}`}>
          <div className="toast-icon">
            {toast.type === "error" ? (
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                <circle cx="12" cy="12" r="10" />
                <line x1="12" y1="8" x2="12" y2="12" />
                <line x1="12" y1="16" x2="12.01" y2="16" />
              </svg>
            ) : toast.type === "warning" ? (
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                <path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z" />
                <line x1="12" y1="9" x2="12" y2="13" />
                <line x1="12" y1="17" x2="12.01" y2="17" />
              </svg>
            ) : (
              <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2">
                <circle cx="12" cy="12" r="10" />
                <line x1="12" y1="16" x2="12" y2="12" />
                <line x1="12" y1="8" x2="12.01" y2="8" />
              </svg>
            )}
          </div>
          <span className="toast-message">{toast.message}</span>
          <button className="toast-close" onClick={() => setToast(null)} title="Закрыть">
            ×
          </button>
        </div>
      )}

      {/* Bottom Running / Progress Bar for Background Scan or Playlist Loading */}
      {(bgScanProgress || isPlaylistLoading) && (() => {
        const isIndexing = bgScanProgress?.phase === "indexing" && (bgScanProgress.total ?? 0) > 0;
        const pct = isIndexing
          ? Math.min(100, Math.round((bgScanProgress!.scanned / bgScanProgress!.total) * 100))
          : null;
        const tooltip = bgScanProgress
          ? isIndexing
            ? `Индексация библиотеки: ${bgScanProgress.scanned} / ${bgScanProgress.total} (${pct}%)`
            : "Поиск аудиофайлов в папке..."
          : "Загрузка треков в плейлист...";

        return (
          <div
            className={`app-running-bar ${pct === null ? "indeterminate" : ""}`}
            title={tooltip}
          >
            {pct !== null && (
              <div className="app-running-bar-fill" style={{ width: `${pct}%` }} />
            )}
          </div>
        );
      })()}

      {/* Inactive overlay while a music downloader plugin is open */}
      {mainLockState.locked && (
        <div className="main-window-lock-overlay" aria-live="polite">
          <div className="main-window-lock-card">
            <div className="main-window-lock-icon" aria-hidden="true">
              <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                <rect x="4" y="11" width="16" height="10" rx="2" />
                <path d="M8 11V7a4 4 0 0 1 8 0v4" />
              </svg>
            </div>
            <div className="main-window-lock-title">Основное окно плеера неактивно</div>
            <div className="main-window-lock-desc">
              Воспроизведение остановлено на время работы плагина «{mainLockState.pluginTitle || "Загрузчик музыки"}».
              <br />
              Закройте окно плагина, чтобы вернуться к плееру.
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default App;