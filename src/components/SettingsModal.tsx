import React, { useState, useEffect, useLayoutEffect, useCallback, useRef } from "react";
import { createPortal } from "react-dom";
import { emit, listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import QRCode from "qrcode";
import {
  computeDropdownPlacement,
  DropdownPlacement,
} from "../utils/dropdownPosition";
import {
  WindowCloseIcon,
  SettingsIcon,
  FolderIcon,
} from "../assets/icons";
import appIcon from "../assets/icon-nobg.png";
import {
  invokePickFolder,
  invokeStartBackgroundScan,
  invokeGetScanStatus,
  invokeGetLibraryFolder,
  invokeGetLibraryStats,
  invokeResetDatabase,
  invokeCleanupMissingTracks,
  invokeSetCrossfadeDuration,
  invokeSetFadeDuration,
  invokeSetLoudnessNormalizationMode,
  LoudnessNormalizationMode,
  invokeGetPlugins,
  invokeInstallPlugin,
  invokeUpdatePlugin,
  invokeRemovePlugin,
  invokeTogglePlugin,
  invokeSaveSetting,
  invokeGetAllSettings,
  invokeStartWebServer,
  invokeStopWebServer,
  invokeGetWebServerStatus,
  invokeGetLocalIp,
  invokeSyncWebServerState,
  invokeGetAnalysisStatus,
  invokeStartFullAnalysis,
  invokeOpenExternalUrl,
  invokeOpenErrorLog,
  invokeClearCoverCache,
  invokeOpenSubwindow,
  invokeGetAudioDevices,
  invokeSetAudioOutputDevice,
  AudioOutputDeviceDto,
  DiscoveredPluginDto,
  LibraryStatsDto,
  AnalysisStatus,
  ScanProgressPayload,
  AppUpdateStateDto,
  UpdateDownloadProgressPayload,
  invokeGetCachedUpdateState,
  invokeCheckAppUpdate,
  invokeDismissUpdateBadge,
  invokeDownloadAndRunUpdate,
} from "../utils/audioBridge";
import { AccentSoftenMode } from "../utils/colorExtractor";
import { THEME_REGISTRY, ThemeId, applyThemeToDocument, normalizeThemeId } from "../themes/registry";
import "./SettingsModal.css";

interface SettingsModalProps {
  isOpen: boolean;
  onClose: () => void;
  accentColor: string;
  onAccentColorChange: (color: string) => void;
  dynamicColorEnabled: boolean;
  onToggleDynamicColor: (enabled: boolean) => void;
  softenAccentMode: AccentSoftenMode;
  onChangeSoftenAccentMode: (mode: AccentSoftenMode) => void;
  onOpenFolderScanner: (folderPath?: string) => void;
  playlistDisplayMode: "artist_top" | "title_top";
  onChangePlaylistDisplayMode: (mode: "artist_top" | "title_top") => void;
  showBitrateBadge: boolean;
  onToggleShowBitrateBadge: (show: boolean) => void;
}

const ACCENT_PRESETS = [
  { hex: "#ed6a02", name: "Оригинальный оранжевый" },
  { hex: "#ffc150", name: "Янтарный" },
  { hex: "#f28160", name: "Коралловый" },
  { hex: "#ff4444", name: "Красный" },
  { hex: "#f20d25", name: "Алый" },
  { hex: "#e91e63", name: "Розовый" },
  { hex: "#faadd3", name: "Нежно-розовый" },
  { hex: "#9c27b0", name: "Фиолетовый" },
  { hex: "#673ab7", name: "Глубокий фиолетовый" },
  { hex: "#3f51b5", name: "Индиго" },
  { hex: "#2196f3", name: "Синий" },
  { hex: "#00bcd4", name: "Голубой" },
  { hex: "#009688", name: "Бирюзовый" },
  { hex: "#0a8751", name: "Изумрудно-зелёный" },
  { hex: "#4caf50", name: "Зеленый" },
  { hex: "#8bc34a", name: "Светло-зеленый" },
  { hex: "#977c64", name: "Коричневый" },
  { hex: "#84a2be", name: "Серо-голубой" },
  { hex: "#607884", name: "Серо-стальной" },
];

interface CustomSelectOption {
  value: string | number;
  label: string;
}

const CustomSelect: React.FC<{
  value: string | number;
  options: CustomSelectOption[];
  onChange: (val: any) => void;
  onOpen?: () => void;
  className?: string;
}> = ({ value, options, onChange, onOpen, className }) => {
  const [open, setOpen] = useState(false);
  const [placement, setPlacement] = useState<DropdownPlacement | null>(null);
  const ref = useRef<HTMLDivElement>(null);
  const dropdownRef = useRef<HTMLDivElement>(null);

  const updatePlacement = useCallback(() => {
    const el = ref.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    if (rect.bottom < 0 || rect.top > window.innerHeight) {
      setOpen(false);
      return;
    }
    const estimatedHeight = options.length * 38 + 4;
    setPlacement(computeDropdownPlacement(rect, rect.width, 360, estimatedHeight));
  }, [options.length]);

  useLayoutEffect(() => {
    if (!open) {
      setPlacement(null);
      return;
    }
    updatePlacement();
    const timer = window.requestAnimationFrame(() => {
      const activeEl = dropdownRef.current?.querySelector(".custom-select-option.active");
      if (activeEl instanceof HTMLElement) {
        activeEl.scrollIntoView({ block: "nearest" });
      }
    });
    return () => window.cancelAnimationFrame(timer);
  }, [open, updatePlacement]);

  useEffect(() => {
    if (!open) return;
    const handleOutside = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        ref.current &&
        !ref.current.contains(target) &&
        (!dropdownRef.current || !dropdownRef.current.contains(target))
      ) {
        setOpen(false);
      }
    };
    const handleScroll = (e: Event) => {
      if (dropdownRef.current && dropdownRef.current.contains(e.target as Node)) {
        return;
      }
      updatePlacement();
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    window.addEventListener("mousedown", handleOutside);
    window.addEventListener("scroll", handleScroll, true);
    window.addEventListener("resize", updatePlacement);
    window.addEventListener("keydown", handleKey);
    return () => {
      window.removeEventListener("mousedown", handleOutside);
      window.removeEventListener("scroll", handleScroll, true);
      window.removeEventListener("resize", updatePlacement);
      window.removeEventListener("keydown", handleKey);
    };
  }, [open, updatePlacement]);

  const selected = options.find((o) => o.value === value) || options[0];

  return (
    <div className={`custom-select-container ${className || ""}`} ref={ref}>
      <button
        type="button"
        className="custom-select-trigger"
        onClick={() => {
          setOpen((prev) => {
            const next = !prev;
            if (next && onOpen) onOpen();
            return next;
          });
        }}
      >
        <span className="custom-select-label">{selected?.label}</span>
        <span className="custom-select-arrow">{open ? "▲" : "▼"}</span>
      </button>
      {open && placement && createPortal(
        <div
          ref={dropdownRef}
          className={`custom-select-dropdown ${placement.openUpwards ? "open-upwards" : ""}`}
          style={{
            left: `${placement.left}px`,
            width: `${placement.width}px`,
            maxHeight: `${placement.maxHeight}px`,
            ...(placement.openUpwards
              ? { bottom: `${placement.bottom}px` }
              : { top: `${placement.top}px` }),
          }}
        >
          {options.map((opt) => (
            <div
              key={String(opt.value)}
              className={`custom-select-option ${opt.value === value ? "active" : ""}`}
              onClick={() => {
                onChange(opt.value);
                setOpen(false);
              }}
            >
              <span>{opt.label}</span>
              {opt.value === value && <span className="custom-select-check">✓</span>}
            </div>
          ))}
        </div>,
        document.body
      )}
    </div>
  );
};

function formatBytes(bytes: number): string {
  if (bytes === 0) return "0 Б";
  const k = 1024;
  const sizes = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return `${(bytes / Math.pow(k, i)).toFixed(1)} ${sizes[i]}`;
}

export const SettingsModal: React.FC<SettingsModalProps> = ({
  isOpen,
  onClose,
  accentColor,
  onAccentColorChange,
  dynamicColorEnabled,
  onToggleDynamicColor,
  softenAccentMode,
  onChangeSoftenAccentMode,
  onOpenFolderScanner,
  playlistDisplayMode,
  onChangePlaylistDisplayMode,
  showBitrateBadge,
  onToggleShowBitrateBadge,
}) => {
  const [activeTab, setActiveTab] = useState<"main" | "appearance" | "webserver" | "plugins" | "system" | "about">("main");
  
  // Main tab state
  const [libraryFolder, setLibraryFolder] = useState<string>("");
  const [crossfade, setCrossfade] = useState<number>(3.0);
  const [fadeDuration, setFadeDuration] = useState<number>(0.5);
  const [loudnessNormMode, setLoudnessNormMode] = useState<LoudnessNormalizationMode>("all");
  const [similarityPrecision, setSimilarityPrecision] = useState<number>(20);
  const [maxSimilarTracks, setMaxSimilarTracks] = useState<number>(100);
  const [languageFilter, setLanguageFilter] = useState<string>("off");

  // Appearance theme & mini-widget state
  const [uiTheme, setUiTheme] = useState<ThemeId>("oled-black");
  const [miniWidgetOnMinimize, setMiniWidgetOnMinimize] = useState<boolean>(false);
  const [miniWidgetOpacity, setMiniWidgetOpacity] = useState<number>(40);

  // Web server state
  const [webServerEnabled, setWebServerEnabled] = useState<boolean>(false);
  const [webServerPort, setWebServerPort] = useState<number>(8080);
  const [portInputStr, setPortInputStr] = useState<string>("8080");
  const [allowRemoteShutdown, setAllowRemoteShutdown] = useState<boolean>(false);
  const [webServerUrl, setWebServerUrl] = useState<string>("");
  const [localIp, setLocalIp] = useState<string>("127.0.0.1");
  const [qrDataUrl, setQrDataUrl] = useState<string>("");
  const portDebounceRef = useRef<any>(null);

  // System & Analysis state
  const [preventSleep, setPreventSleep] = useState<boolean>(true);
  const [idleShutdown, setIdleShutdown] = useState<number>(0);
  const [audioOutputDevice, setAudioOutputDevice] = useState<string>("");
  const [audioDevices, setAudioDevices] = useState<AudioOutputDeviceDto[]>([]);
  const [isRefreshingDevices, setIsRefreshingDevices] = useState<boolean>(false);
  const [stats, setStats] = useState<LibraryStatsDto | null>(null);
  const [analysisStatus, setAnalysisStatus] = useState<AnalysisStatus | null>(null);
  const [isCleaning, setIsCleaning] = useState<boolean>(false);
  const [isScanning, setIsScanning] = useState<boolean>(false);
  const [scanProgress, setScanProgress] = useState<ScanProgressPayload | null>(null);
  const [scanStatusText, setScanStatusText] = useState<string>("");
  const [systemMessage, setSystemMessage] = useState<string>("");

  // Plugins tab state
  const [plugins, setPlugins] = useState<DiscoveredPluginDto[]>([]);
  const [loadingPlugins, setLoadingPlugins] = useState<boolean>(false);
  const [closeSettingsOnPluginOpen, setCloseSettingsOnPluginOpen] = useState<boolean>(false);
  const [pluginNotice, setPluginNotice] = useState<{ text: string; isError?: boolean } | null>(null);
  const [confirmRemovePlugin, setConfirmRemovePlugin] = useState<DiscoveredPluginDto | null>(null);

  useEffect(() => {
    if (!pluginNotice) return;
    const timer = window.setTimeout(() => {
      setPluginNotice(null);
    }, 10000);
    return () => window.clearTimeout(timer);
  }, [pluginNotice]);

  // App Updates state
  const [updateState, setUpdateState] = useState<AppUpdateStateDto | null>(null);
  const [isCheckingUpdate, setIsCheckingUpdate] = useState<boolean>(false);
  const [updateStatusText, setUpdateStatusText] = useState<string>("");
  const [isUpdateModalOpen, setIsUpdateModalOpen] = useState<boolean>(false);
  const [isDownloadingUpdate, setIsDownloadingUpdate] = useState<boolean>(false);
  const [downloadProgress, setDownloadProgress] = useState<UpdateDownloadProgressPayload | null>(null);
  const [downloadError, setDownloadError] = useState<string>("");

  // Load initial settings and stats from SQLite & check server status
  useEffect(() => {
    if (!isOpen) return;

    (async () => {
      const folder = await invokeGetLibraryFolder();
      if (folder) setLibraryFolder(folder);

      const st = await invokeGetLibraryStats();
      if (st) setStats(st);

      const an = await invokeGetAnalysisStatus();
      if (an) setAnalysisStatus(an);

      const scanSt = await invokeGetScanStatus();
      if (scanSt?.is_scanning) {
        const p = scanSt.progress || { phase: "discovering", scanned: 0, total: 0, current_file: "" };
        setIsScanning(true);
        setScanProgress(p);
        const msg =
          p.phase === "indexing"
            ? `Индексация тегов: ${p.scanned.toLocaleString()} / ${p.total.toLocaleString()}${p.current_file ? ` — ${p.current_file}` : ""}`
            : p.scanned > 0
              ? `Поиск аудиофайлов: просмотрено ${p.scanned.toLocaleString()} (новых: ${p.total.toLocaleString()})...`
              : "Поиск новых аудиофайлов в папке...";
        setScanStatusText(msg);
        setSystemMessage(msg);
      }

      const all = await invokeGetAllSettings();
      if (all.ui_theme) setUiTheme(normalizeThemeId(all.ui_theme));
      if (all.crossfade_duration) setCrossfade(parseFloat(all.crossfade_duration));
      if (all.fade_duration) setFadeDuration(parseFloat(all.fade_duration));
      if (all.loudness_normalization_mode) {
        const m = all.loudness_normalization_mode as LoudnessNormalizationMode;
        if (m === "off" || m === "all" || m === "quiet_only" || m === "loud_only") {
          setLoudnessNormMode(m);
        }
      } else if (all.loudness_normalization_enabled !== undefined) {
        setLoudnessNormMode(
          all.loudness_normalization_enabled === "false" ||
            all.loudness_normalization_enabled === "0"
            ? "off"
            : "all"
        );
      }
      if (all.similarity_precision) setSimilarityPrecision(parseInt(all.similarity_precision, 10));
      if (all.max_similar_tracks) setMaxSimilarTracks(parseInt(all.max_similar_tracks, 10));
      if (all.language_filter) setLanguageFilter(all.language_filter);
      if (all.prevent_sleep !== undefined) setPreventSleep(all.prevent_sleep === "true");
      if (all.idle_shutdown) setIdleShutdown(parseInt(all.idle_shutdown, 10));
      setAudioOutputDevice(all.audio_output_device ? String(all.audio_output_device) : "");
      invokeGetAudioDevices().then(setAudioDevices).catch(() => {});
      if (all.mini_widget_on_minimize !== undefined) {
        setMiniWidgetOnMinimize(all.mini_widget_on_minimize === "true" || all.mini_widget_on_minimize === "1");
      }
      if (all.mini_widget_opacity !== undefined) {
        const op = parseInt(all.mini_widget_opacity, 10);
        if (!isNaN(op)) setMiniWidgetOpacity(op);
      }

      if (all.web_server_enabled !== undefined) {
        setWebServerEnabled(all.web_server_enabled === "true");
      }
      if (all.web_server_port) {
        const p = parseInt(all.web_server_port, 10) || 8080;
        setWebServerPort(p);
        setPortInputStr(String(p));
      }
      if (all.allow_remote_shutdown !== undefined) {
        setAllowRemoteShutdown(all.allow_remote_shutdown === "true");
      }
      if (all.close_settings_on_plugin_open !== undefined) {
        setCloseSettingsOnPluginOpen(all.close_settings_on_plugin_open === "true");
      }

      const srvStatus = await invokeGetWebServerStatus();
      if (srvStatus) {
        setWebServerEnabled(srvStatus.is_running);
        setWebServerPort(srvStatus.port);
        setPortInputStr(String(srvStatus.port));
        setAllowRemoteShutdown(srvStatus.allow_remote_shutdown);
        setWebServerUrl(srvStatus.url);
        setLocalIp(srvStatus.local_ip);
      } else {
        const ip = await invokeGetLocalIp();
        setLocalIp(ip);
        setWebServerUrl(`http://${ip}:${all.web_server_port || 8080}`);
      }

      // Load plugins
      setLoadingPlugins(true);
      const pls = await invokeGetPlugins();
      setPlugins(pls);
      setLoadingPlugins(false);
    })();
  }, [isOpen]);

  // Live polling and progress listeners while settings is open
  useEffect(() => {
    if (!isOpen) return;
    let unlistenCleanup: (() => void) | undefined;
    let unlistenScanProgress: (() => void) | undefined;
    let unlistenScanCompleted: (() => void) | undefined;
    let unlistenScanError: (() => void) | undefined;
    let unlistenUpdateState: (() => void) | undefined;
    let unlistenUpdateDownload: (() => void) | undefined;

    invokeGetCachedUpdateState().then((dto) => {
      if (!dto) return;
      setUpdateState(dto);
      if (dto.has_update && dto.available && !dto.badge_dismissed) {
        void invokeDismissUpdateBadge(dto.available.version);
      }
    });

    listen<AppUpdateStateDto>("app-update-state-changed", (e) => {
      if (e.payload) {
        setUpdateState(e.payload);
      }
    }).then((fn) => {
      unlistenUpdateState = fn;
    });

    listen<UpdateDownloadProgressPayload>("app-update-download-progress", (e) => {
      if (e.payload) {
        setDownloadProgress(e.payload);
      }
    }).then((fn) => {
      unlistenUpdateDownload = fn;
    });

    listen<{ checked: number; total: number }>("cleanup-progress", (e) => {
      if (e.payload && e.payload.total > 0) {
        setSystemMessage(
          `Проверка файлов на диске: ${e.payload.checked} / ${e.payload.total}...`
        );
      }
    }).then((fn) => {
      unlistenCleanup = fn;
    });

    listen<ScanProgressPayload>("scan-progress", (e) => {
      const p = e.payload;
      if (!p) return;
      setScanProgress(p);
      if (p.phase === "finished") {
        setIsScanning(false);
        setScanProgress(null);
        setScanStatusText((prev) =>
          prev.startsWith("Поиск") || prev.startsWith("Индексация тегов:") ? "" : prev
        );
      } else if (p.phase === "discovering") {
        setIsScanning(true);
        const msg =
          p.scanned > 0
            ? `Поиск аудиофайлов: просмотрено ${p.scanned.toLocaleString()} (новых: ${p.total.toLocaleString()})...`
            : "Поиск аудиофайлов в папке...";
        setScanStatusText(msg);
        setSystemMessage(msg);
      } else if (p.phase === "indexing") {
        setIsScanning(true);
        const msg = `Индексация тегов: ${p.scanned.toLocaleString()} / ${p.total.toLocaleString()}${p.current_file ? ` — ${p.current_file}` : ""}`;
        setScanStatusText(msg);
        setSystemMessage(msg);
      }
    }).then((fn) => {
      unlistenScanProgress = fn;
    });

    listen<{ total_found?: number; updated?: number; elapsed_ms?: number }>(
      "scan-completed",
      async (e) => {
        setIsScanning(false);
        setScanProgress(null);
        const { total_found = 0, updated = 0, elapsed_ms = 0 } = e.payload || {};
        const msg = `Индексация завершена: найдено ${total_found.toLocaleString()} треков (обновлено ${updated.toLocaleString()}) за ${(elapsed_ms / 1000).toFixed(1)}с.`;
        setScanStatusText(msg);
        setSystemMessage(msg);
        const [st, an] = await Promise.all([
          invokeGetLibraryStats(),
          invokeGetAnalysisStatus(),
        ]);
        if (st) setStats(st);
        if (an) setAnalysisStatus(an);
      }
    ).then((fn) => {
      unlistenScanCompleted = fn;
    });

    listen<string>("scan-error", (e) => {
      setIsScanning(false);
      setScanProgress(null);
      const msg = `Ошибка сканирования: ${e.payload || "неизвестная ошибка"}`;
      setScanStatusText(msg);
      setSystemMessage(msg);
    }).then((fn) => {
      unlistenScanError = fn;
    });

    const interval = setInterval(async () => {
      const an = await invokeGetAnalysisStatus();
      if (an) setAnalysisStatus(an);

      const scanSt = await invokeGetScanStatus();
      if (scanSt?.is_scanning) {
        const p = scanSt.progress || { phase: "discovering", scanned: 0, total: 0, current_file: "" };
        setIsScanning(true);
        setScanProgress(p);
        const msg =
          p.phase === "indexing"
            ? `Индексация тегов: ${p.scanned.toLocaleString()} / ${p.total.toLocaleString()}${p.current_file ? ` — ${p.current_file}` : ""}`
            : p.scanned > 0
              ? `Поиск аудиофайлов: просмотрено ${p.scanned.toLocaleString()} (новых: ${p.total.toLocaleString()})...`
              : "Поиск новых аудиофайлов в папке...";
        setScanStatusText(msg);
        setSystemMessage(msg);
      } else if (scanSt && !scanSt.is_scanning) {
        setIsScanning(false);
        setScanProgress(null);
      }
      const st = await invokeGetLibraryStats();
      if (st) setStats(st);
    }, 2000);
    return () => {
      clearInterval(interval);
      if (unlistenCleanup) unlistenCleanup();
      if (unlistenScanProgress) unlistenScanProgress();
      if (unlistenScanCompleted) unlistenScanCompleted();
      if (unlistenScanError) unlistenScanError();
      if (unlistenUpdateState) unlistenUpdateState();
      if (unlistenUpdateDownload) unlistenUpdateDownload();
    };
  }, [isOpen]);

  if (!isOpen) return null;

  const startFolderScan = async (
    targetFolder: string,
    clearExisting: boolean,
    initialMsg: string
  ) => {
    setIsScanning(true);
    setScanProgress({ phase: "discovering", scanned: 0, total: 0, current_file: "" });
    setScanStatusText(initialMsg);
    setSystemMessage(initialMsg);
    try {
      await invokeStartBackgroundScan(targetFolder, clearExisting);
    } catch (err) {
      setIsScanning(false);
      setScanProgress(null);
      const errMsg = `Ошибка запуска сканирования: ${err}`;
      setScanStatusText(errMsg);
      setSystemMessage(errMsg);
    }
  };

  const renderScanProgressBar = () => {
    if (!isScanning) return null;
    const isIndexing = scanProgress?.phase === "indexing" && (scanProgress.total ?? 0) > 0;
    const pct = isIndexing
      ? Math.min(100, Math.round((scanProgress!.scanned / scanProgress!.total) * 100))
      : null;

    return (
      <div className="settings-scan-progress-row">
        <div className="settings-scan-progress-track">
          <div
            className={`settings-scan-progress-fill ${pct === null ? "indeterminate" : ""}`}
            style={pct !== null ? { width: `${pct}%` } : undefined}
          />
        </div>
        {pct !== null && <span className="settings-scan-progress-pct">{pct}%</span>}
      </div>
    );
  };

  const handlePickFolder = async () => {
    if (isScanning || isCleaning) return;
    const picked = await invokePickFolder();
    if (picked) {
      const norm = (p: string) => p.replace(/[/\\]+/g, "/").replace(/\/+$/, "").toLowerCase();
      const rootChanged = Boolean(libraryFolder && norm(libraryFolder) !== norm(picked));
      setLibraryFolder(picked);
      await startFolderScan(
        picked,
        rootChanged,
        rootChanged
          ? "Смена корневой папки и индексация библиотеки..."
          : "Пересканирование основной папки..."
      );
    }
  };

  const handleCrossfadeChange = (val: number) => {
    setCrossfade(val);
    invokeSetCrossfadeDuration(val);
    invokeSaveSetting("crossfade_duration", String(val));
  };

  const handleFadeDurationChange = (val: number) => {
    setFadeDuration(val);
    invokeSetFadeDuration(val);
    invokeSaveSetting("fade_duration", String(val));
  };

  const handleLoudnessNormModeChange = (val: LoudnessNormalizationMode) => {
    setLoudnessNormMode(val);
    invokeSetLoudnessNormalizationMode(val);
    invokeSaveSetting("loudness_normalization_mode", val);
  };

  const handleSimilarityPrecisionChange = (val: number) => {
    setSimilarityPrecision(val);
    const value = String(val);
    invokeSaveSetting("similarity_precision", value);
    emit("settings-changed", { key: "similarity_precision", value }).catch(() => {});
  };

  const handleMaxSimilarTracksChange = (val: number) => {
    setMaxSimilarTracks(val);
    const value = String(val);
    invokeSaveSetting("max_similar_tracks", value);
    emit("settings-changed", { key: "max_similar_tracks", value }).catch(() => {});
  };

  const handleLanguageFilterChange = (val: string) => {
    setLanguageFilter(val);
    invokeSaveSetting("language_filter", val);
    emit("settings-changed", { key: "language_filter", value: val }).catch(() => {});
  };

  const handleSelectTheme = async (themeId: ThemeId) => {
    setUiTheme(themeId);
    applyThemeToDocument(themeId);
    await invokeSaveSetting("ui_theme", themeId);
    invoke("set_windows_theme_corners_cmd", { themeId }).catch(() => {});
    emit("theme-changed", { themeId }).catch(() => {});
  };

  const handlePreventSleepChange = (val: boolean) => {
    setPreventSleep(val);
    invokeSaveSetting("prevent_sleep", String(val));
  };

  const handleIdleShutdownChange = (val: number) => {
    setIdleShutdown(val);
    invokeSaveSetting("idle_shutdown", String(val));
  };

  const refreshAudioDevices = async (withSpinner = false) => {
    if (withSpinner) setIsRefreshingDevices(true);
    try {
      const devs = await invokeGetAudioDevices();
      setAudioDevices(devs);
    } finally {
      if (withSpinner) setIsRefreshingDevices(false);
    }
  };

  const handleAudioOutputDeviceChange = async (deviceId: string) => {
    setAudioOutputDevice(deviceId);
    await invokeSetAudioOutputDevice(deviceId || null);
  };

  useEffect(() => {
    if (!isOpen || activeTab !== "system") return;
    refreshAudioDevices(false);
    const id = window.setInterval(() => refreshAudioDevices(false), 2000);
    return () => window.clearInterval(id);
  }, [isOpen, activeTab]);

  const handleTogglePluginItem = async (plugin: DiscoveredPluginDto) => {
    const nextState = !plugin.is_enabled;
    await invokeTogglePlugin(plugin.name, nextState);
    setPlugins((prev) =>
      prev.map((p) => (p.name === plugin.name ? { ...p, is_enabled: nextState } : p))
    );
    try {
      await emit("plugins-changed");
    } catch {}
  };

  const handleInstallPlugin = async () => {
    setPluginNotice(null);
    try {
      const added = await invokeInstallPlugin();
      if (!added) return;
      const list = await invokeGetPlugins();
      setPlugins(list);
      setPluginNotice({ text: `Плагин «${added.display_name}» (v${added.version}) добавлен.` });
      try {
        await emit("plugins-changed");
      } catch {}
    } catch (err) {
      setPluginNotice({ text: String(err), isError: true });
    }
  };

  const handleUpdatePluginItem = async (pl: DiscoveredPluginDto) => {
    setPluginNotice(null);
    try {
      const updated = await invokeUpdatePlugin(pl.name);
      if (!updated) return;
      const list = await invokeGetPlugins();
      setPlugins(list);
      setPluginNotice({ text: `Плагин «${updated.display_name}» обновлён до v${updated.version}.` });
      try {
        await emit("plugins-changed");
      } catch {}
    } catch (err) {
      setPluginNotice({ text: String(err), isError: true });
    }
  };

  const handleConfirmRemovePlugin = async () => {
    if (!confirmRemovePlugin) return;
    const target = confirmRemovePlugin;
    setPluginNotice(null);
    try {
      await invokeRemovePlugin(target.name);
      setPlugins((prev) => prev.filter((p) => p.name !== target.name));
      setConfirmRemovePlugin(null);
      setPluginNotice({ text: `Плагин «${target.display_name}» удалён.` });
      try {
        await emit("plugins-changed");
      } catch {}
    } catch (err) {
      setConfirmRemovePlugin(null);
      setPluginNotice({ text: `Ошибка удаления: ${String(err)}`, isError: true });
    }
  };

  const handleCleanupMissing = async () => {
    setIsCleaning(true);
    setSystemMessage("Проверка файлов на диске...");
    try {
      const removed = await invokeCleanupMissingTracks();
      setSystemMessage(`Очистка завершена: удалено ${removed} несуществующих записей.`);
      const st = await invokeGetLibraryStats();
      if (st) setStats(st);
    } catch (err) {
      setSystemMessage(`Ошибка очистки: ${err}`);
    } finally {
      setIsCleaning(false);
    }
  };

  // Generate QR code whenever webServerEnabled and URL change
  useEffect(() => {
    if (!webServerEnabled || !webServerUrl) {
      setQrDataUrl("");
      return;
    }
    const isLight = uiTheme === "daylight-studio" || uiTheme === "milk-blush";
    QRCode.toDataURL(webServerUrl, {
      width: 150,
      margin: 1,
      color: {
        dark: isLight ? "#18181b" : "#f4f4f5",
        light: "#00000000",
      },
    })
      .then((url) => setQrDataUrl(url))
      .catch(() => setQrDataUrl(""));
  }, [webServerEnabled, webServerUrl, uiTheme]);

  const FORBIDDEN_PORTS = [21, 22, 80, 443];

  const handleToggleWebServer = async (enabled: boolean) => {
    setWebServerEnabled(enabled);
    await invokeSaveSetting("web_server_enabled", String(enabled));
    if (enabled) {
      const res = await invokeStartWebServer(webServerPort, allowRemoteShutdown);
      if (res) {
        setWebServerUrl(res.url);
        setLocalIp(res.local_ip);
      }
    } else {
      await invokeStopWebServer();
    }
  };

  const handleWebServerPortChange = (rawText: string) => {
    setPortInputStr(rawText);
    if (portDebounceRef.current) clearTimeout(portDebounceRef.current);

    const parsed = parseInt(rawText, 10);
    if (isNaN(parsed) || parsed < 1024 || parsed > 65535 || FORBIDDEN_PORTS.includes(parsed)) {
      return;
    }

    portDebounceRef.current = setTimeout(async () => {
      setWebServerPort(parsed);
      await invokeSaveSetting("web_server_port", String(parsed));
      if (webServerEnabled) {
        const res = await invokeStartWebServer(parsed, allowRemoteShutdown);
        if (res) {
          setWebServerUrl(res.url);
          setLocalIp(res.local_ip);
        }
      } else {
        setWebServerUrl(`http://${localIp}:${parsed}`);
      }
    }, 800);
  };

  const handleAllowRemoteShutdownChange = async (allow: boolean) => {
    setAllowRemoteShutdown(allow);
    await invokeSaveSetting("allow_remote_shutdown", String(allow));
    await invokeSyncWebServerState({ allow_remote_shutdown: allow });
  };

  const handleStartFullAnalysis = async () => {
    setSystemMessage("Запущен непрерывный фоновый анализ всех неразобранных треков...");
    await invokeStartFullAnalysis();
    const an = await invokeGetAnalysisStatus();
    if (an) setAnalysisStatus(an);
  };


  const handleClearCoverCache = async () => {
    try {
      await invokeClearCoverCache();
      setSystemMessage("Дисковый кэш коллажей и обложек очищен.");
      const st = await invokeGetLibraryStats();
      if (st) setStats(st);
    } catch (err) {
      setSystemMessage(`Ошибка очистки кэша: ${err}`);
    }
  };

  const handleResetDatabase = async () => {
    if (isScanning || isCleaning) return;
    if (
      window.confirm(
        "Вы действительно хотите полностью сбросить базу данных плеера и выполнить переиндексацию?"
      )
    ) {
      try {
        setIsScanning(true);
        setScanStatusText("Сброс базы данных...");
        setSystemMessage("Сброс базы данных...");
        await invokeResetDatabase();
        const st = await invokeGetLibraryStats();
        if (st) setStats(st);

        if (libraryFolder && libraryFolder.trim()) {
          await startFolderScan(
            libraryFolder,
            false,
            "Переиндексация библиотеки после сброса..."
          );
        } else {
          setIsScanning(false);
          setScanStatusText("");
          setSystemMessage("База данных очищена. Выберите папку с музыкой.");
          onOpenFolderScanner();
        }
      } catch (err) {
        setIsScanning(false);
        const msg = `Ошибка сброса: ${err}`;
        setScanStatusText(msg);
        setSystemMessage(msg);
      }
    }
  };

  const formatCooldownWait = (nextAllowedMs?: number | null): string => {
    if (!nextAllowedMs) return "";
    const diffMs = Math.max(0, nextAllowedMs - Date.now());
    if (diffMs <= 60_000) return "менее минуты";
    const totalMins = Math.ceil(diffMs / 60_000);
    const hours = Math.floor(totalMins / 60);
    const mins = totalMins % 60;
    if (hours > 0 && mins > 0) return `${hours} ч ${mins} мин`;
    if (hours > 0) return `${hours} ч`;
    return `${mins} мин`;
  };

  const formatReleaseDate = (iso?: string): string => {
    if (!iso) return "";
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "";
    return d.toLocaleDateString("ru-RU", {
      day: "numeric",
      month: "long",
      year: "numeric",
    });
  };

  const handleManualCheckUpdate = async () => {
    if (isCheckingUpdate) return;
    setIsCheckingUpdate(true);
    setUpdateStatusText("");
    try {
      const res = await invokeCheckAppUpdate(true);
      if (!res) {
        setUpdateStatusText("Не удалось выполнить проверку обновлений");
        return;
      }
      setUpdateState(res);
      if (res.rate_limited) {
        const wait = formatCooldownWait(res.next_manual_check_at_ms);
        setUpdateStatusText(
          wait
            ? `Повторная проверка возможна через ${wait}`
            : "Ограничение частоты проверки (раз в 12 часов)"
        );
      } else if (res.error) {
        setUpdateStatusText(res.error);
      } else if (res.has_update && res.available) {
        setUpdateStatusText(`Найдена новая версия v${res.available.version}`);
      } else {
        setUpdateStatusText("Установлена актуальная версия");
      }
    } finally {
      setIsCheckingUpdate(false);
    }
  };

  const handleDownloadAndInstall = async () => {
    const setupUrl = updateState?.available?.setup_url;
    if (!setupUrl || isDownloadingUpdate) return;
    setIsDownloadingUpdate(true);
    setDownloadError("");
    setDownloadProgress(null);
    try {
      await invokeDownloadAndRunUpdate(
        setupUrl,
        updateState?.available?.setup_name || undefined
      );
    } catch (err) {
      setDownloadError(typeof err === "string" ? err : String(err));
      setIsDownloadingUpdate(false);
    }
  };

  useEffect(() => {
    if (!isUpdateModalOpen) return;
    const handleEsc = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !isDownloadingUpdate) {
        e.stopPropagation();
        setIsUpdateModalOpen(false);
      }
    };
    window.addEventListener("keydown", handleEsc, true);
    return () => window.removeEventListener("keydown", handleEsc, true);
  }, [isUpdateModalOpen, isDownloadingUpdate]);

  return (
    <div className="settings-modal-overlay" onClick={onClose}>
      <div className="settings-modal-window" onClick={(e) => e.stopPropagation()}>
        {/* Title Bar */}
        <div className="settings-modal-header" data-tauri-drag-region>
          <div className="settings-header-title" data-tauri-drag-region>
            <SettingsIcon size={18} color="var(--accent-color, #fbbf24)" />
            <span>Настройки SonicFlame Player</span>
          </div>
          <button className="settings-close-btn" onClick={onClose} aria-label="Закрыть">
            <WindowCloseIcon size={14} />
          </button>
        </div>

        {/* Body: Sidebar Tabs + Content Area */}
        <div className="settings-modal-body">
          {/* Left Sidebar */}
          <aside className="settings-sidebar">
            <button
              className={`settings-tab-btn ${activeTab === "main" ? "active" : ""}`}
              onClick={() => setActiveTab("main")}
            >
              Основное
            </button>
            <button
              className={`settings-tab-btn ${activeTab === "appearance" ? "active" : ""}`}
              onClick={() => setActiveTab("appearance")}
            >
              Внешний вид
            </button>
            <button
              className={`settings-tab-btn ${activeTab === "plugins" ? "active" : ""}`}
              onClick={() => setActiveTab("plugins")}
            >
              Плагины
            </button>
            <button
              className={`settings-tab-btn ${activeTab === "webserver" ? "active" : ""}`}
              onClick={() => setActiveTab("webserver")}
            >
              Веб-сервер
            </button>
            <button
              className={`settings-tab-btn ${activeTab === "system" ? "active" : ""}`}
              onClick={() => setActiveTab("system")}
            >
              Системные
            </button>
            <button
              className={`settings-tab-btn ${activeTab === "about" ? "active" : ""}`}
              onClick={() => setActiveTab("about")}
            >
              О программе
            </button>
            {updateState?.has_update && updateState.available && (
              <button
                type="button"
                className="settings-sidebar-update-banner"
                onClick={() => {
                  setDownloadError("");
                  setIsUpdateModalOpen(true);
                }}
                title={`Доступна версия v${updateState.available.version} — нажмите, чтобы открыть описание`}
              >
                <span className="sidebar-update-dot" aria-hidden="true" />
                <span className="sidebar-update-texts">
                  <span className="sidebar-update-title">Доступно обновление</span>
                  <span className="sidebar-update-ver">v{updateState.available.version}</span>
                </span>
              </button>
            )}
          </aside>

          {/* Right Content Area */}
          <div className="settings-content">
            {/* 1. Main Tab */}
            {activeTab === "main" && (
              <div className="settings-tab-pane">
                <h4 className="settings-section-title">Библиотека музыки</h4>
                <div className="settings-row folder-row">
                  <span className="settings-label" style={{ flexShrink: 0 }}>Основная папка:</span>
                  <div className="settings-folder-actions">
                    <button
                      className="settings-secondary-btn settings-folder-pick-btn"
                      onClick={handlePickFolder}
                      disabled={isScanning || isCleaning}
                      title={libraryFolder ? `Выбрать папку (текущая: ${libraryFolder})` : "Выбрать основную папку с музыкой"}
                    >
                      <FolderIcon size={15} />
                      <span className="settings-folder-btn-text">
                        {libraryFolder || "Выбрать папку с музыкой..."}
                      </span>
                    </button>
                    <button
                      className={`settings-rescan-icon-btn ${isScanning ? "is-spinning" : ""}`}
                      onClick={() => {
                        if (
                          libraryFolder &&
                          !isScanning &&
                          !isCleaning &&
                          window.confirm(`Запустить повторное сканирование папки «${libraryFolder}»?`)
                        ) {
                          startFolderScan(libraryFolder, false, "Пересканирование основной папки...");
                        }
                      }}
                      disabled={!libraryFolder || isScanning || isCleaning}
                      title="Пересканировать основную папку"
                      aria-label="Пересканировать"
                    >
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
                        <path d="M21 12a9 9 0 1 1-2.64-6.36" />
                        <polyline points="21 3 21 9 15 9" />
                      </svg>
                    </button>
                  </div>
                </div>
                {scanStatusText && (
                  <div className="settings-system-notice" style={{ marginTop: "6px" }}>
                    <span>{scanStatusText}</span>
                    {renderScanProgressBar()}
                  </div>
                )}

                <div className="settings-separator" />

                <h4 className="settings-section-title">Рекомендации и похожие треки</h4>
                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Точность подбора треков</span>
                    <span className="settings-subtext">Баланс между схожестью BPM, энергетики и жанра</span>
                  </div>
                  <div className="settings-slider-wrapper">
                    <span className="settings-slider-value">{similarityPrecision}</span>
                    <input
                      type="range"
                      min={0}
                      max={40}
                      step={1}
                      value={similarityPrecision}
                      onChange={(e) => handleSimilarityPrecisionChange(parseInt(e.target.value, 10))}
                      className="settings-range-input"
                    />
                  </div>
                </div>

                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Количество похожих треков</span>
                    <span className="settings-subtext">Размер создаваемого динамического радио-микса (от 50 до 300)</span>
                  </div>
                  <div className="settings-slider-wrapper">
                    <span className="settings-slider-value">{maxSimilarTracks} шт</span>
                    <input
                      type="range"
                      min={50}
                      max={300}
                      step={50}
                      value={maxSimilarTracks}
                      onChange={(e) => handleMaxSimilarTracksChange(parseInt(e.target.value, 10))}
                      className="settings-range-input"
                    />
                  </div>
                </div>

                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Фильтр языка при подборе</span>
                  </div>
                  <CustomSelect
                    value={languageFilter}
                    onChange={(val) => handleLanguageFilterChange(val)}
                    options={[
                      { value: "off", label: "Не учитывать" },
                      { value: "penalty", label: "Понижать вес другого языка" },
                      { value: "exclude", label: "Исключать другой язык" },
                    ]}
                  />
                </div>

                <div className="settings-separator" />

                <h4 className="settings-section-title">Воспроизведение и DSP</h4>
                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Выравнивание громкости треков</span>
                    <span className="settings-subtext">Тихие треки подтягиваются к уровню громких (-10.5 LUFS), приглушение выравнивает все к -14 LUFS</span>
                  </div>
                  <CustomSelect
                    value={loudnessNormMode}
                    onChange={(val) => handleLoudnessNormModeChange(val as LoudnessNormalizationMode)}
                    options={[
                      { value: "off", label: "Выключено" },
                      { value: "all", label: "Включено" },
                      { value: "quiet_only", label: "Только для тихих" },
                      { value: "loud_only", label: "Только для громких" },
                    ]}
                  />
                </div>

                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Длительность кроссфейда при смене трека</span>
                    <span className="settings-subtext">Плавный переход между треками без щелчков</span>
                  </div>
                  <div className="settings-slider-wrapper">
                    <span className="settings-slider-value">{crossfade.toFixed(1)}с</span>
                    <input
                      type="range"
                      min={0}
                      max={10}
                      step={0.5}
                      value={crossfade}
                      onChange={(e) => handleCrossfadeChange(parseFloat(e.target.value))}
                      className="settings-range-input"
                    />
                  </div>
                </div>

                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Длительность затухания и нарастания</span>
                    <span className="settings-subtext">Плавный fade-out на паузе/стопе и fade-in при старте</span>
                  </div>
                  <div className="settings-slider-wrapper">
                    <span className="settings-slider-value">{fadeDuration.toFixed(1)}с</span>
                    <input
                      type="range"
                      min={0}
                      max={3}
                      step={0.1}
                      value={fadeDuration}
                      onChange={(e) => handleFadeDurationChange(parseFloat(e.target.value))}
                      className="settings-range-input"
                    />
                  </div>
                </div>
              </div>
            )}

            {/* 2. Appearance Tab */}
            {activeTab === "appearance" && (
              <div className="settings-tab-pane">
                <h4 className="settings-section-title">Тема оформления</h4>
                <div className="settings-theme-grid">
                  {THEME_REGISTRY.map((theme) => (
                    <button
                      key={theme.id}
                      type="button"
                      className={`settings-theme-card ${uiTheme === theme.id ? "active" : ""}`}
                      onClick={() => handleSelectTheme(theme.id)}
                      title={theme.description}
                    >
                      <div
                        className="settings-theme-preview"
                        style={{ backgroundColor: theme.previewColors[0] }}
                      >
                        <span
                          className="settings-theme-preview-surface"
                          style={{ backgroundColor: theme.previewColors[1] }}
                        />
                        <span
                          className="settings-theme-preview-accent"
                          style={{ backgroundColor: theme.previewColors[2] }}
                        />
                      </div>
                      <span className="settings-theme-name">{theme.name}</span>
                      <span className="settings-theme-desc">{theme.description}</span>
                    </button>
                  ))}
                </div>

                <h4 className="settings-section-title">Цветовая палитра</h4>
                <div className="settings-row vertical">
                  <span className="settings-label">Акцентный цвет оформления:</span>
                  <div className="settings-accent-colors">
                    {ACCENT_PRESETS.map((preset) => (
                      <button
                        key={preset.hex}
                        className={`settings-color-circle ${accentColor === preset.hex ? "active" : ""}`}
                        style={{ backgroundColor: preset.hex }}
                        onClick={() => onAccentColorChange(preset.hex)}
                        title={preset.name}
                      />
                    ))}
                  </div>
                </div>

                <label className="settings-checkbox-item">
                  <input
                    type="checkbox"
                    checked={dynamicColorEnabled}
                    onChange={(e) => onToggleDynamicColor(e.target.checked)}
                    className="settings-checkbox"
                  />
                  <div className="settings-checkbox-text">
                    <span className="settings-label">Динамический акцентный цвет</span>
                    <span className="settings-subtext">Автоматически извлекать преобладающий тон из обложки текущего трека</span>
                  </div>
                </label>

                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Смягчение акцентного цвета</span>
                    <span className="settings-subtext">Приглушает излишне яркие и контрастные цвета на тёмном фоне</span>
                  </div>
                  <CustomSelect
                    value={softenAccentMode}
                    onChange={(val) => onChangeSoftenAccentMode(val as AccentSoftenMode)}
                    options={[
                      { value: "off", label: "Чистый цвет" },
                      { value: "light", label: "Лёгкое смягчение" },
                      { value: "strong", label: "Сильное смягчение" },
                    ]}
                  />
                </div>

                <div className="settings-separator" />

                <h4 className="settings-section-title">Мини-виджет при сворачивании</h4>
                <label className="settings-checkbox-item">
                  <input
                    type="checkbox"
                    checked={miniWidgetOnMinimize}
                    onChange={async (e) => {
                      const val = e.target.checked;
                      setMiniWidgetOnMinimize(val);
                      await invokeSaveSetting("mini_widget_on_minimize", String(val));
                      try {
                        await emit("settings-changed", { key: "mini_widget_on_minimize", value: String(val) });
                      } catch {}
                    }}
                    className="settings-checkbox"
                  />
                  <div className="settings-checkbox-text">
                    <span className="settings-label">Включать виджет при сворачивании</span>
                    <span className="settings-subtext">
                      При сворачивании скрывает плеер в системный трей и отображает компактный оверлей поверх окон
                    </span>
                  </div>
                </label>

                <div className="settings-row" style={{ opacity: miniWidgetOnMinimize ? 1 : 0.45, pointerEvents: miniWidgetOnMinimize ? "auto" : "none" }}>
                  <div className="settings-row-text">
                    <span className="settings-label">Прозрачность мини-виджета</span>
                    <span className="settings-subtext">Прозрачность фона в режиме ожидания (при наведении всегда 0%)</span>
                  </div>
                  <CustomSelect
                    value={String(miniWidgetOpacity)}
                    onChange={async (val) => {
                      const num = parseInt(val, 10);
                      if (!isNaN(num)) {
                        setMiniWidgetOpacity(num);
                        await invokeSaveSetting("mini_widget_opacity", String(num));
                        try {
                          await emit("settings-changed", { key: "mini_widget_opacity", value: String(num) });
                        } catch {}
                      }
                    }}
                    options={[0, 10, 20, 30, 40, 50, 60, 70, 80].map((v) => ({
                      value: String(v),
                      label: `${v}%`,
                    }))}
                  />
                </div>

                <div className="settings-separator" />

                <h4 className="settings-section-title">Отображение плейлиста</h4>
                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Формат строк в плейлисте</span>
                  </div>
                  <CustomSelect
                    value={playlistDisplayMode}
                    onChange={(val) => onChangePlaylistDisplayMode(val as any)}
                    options={[
                      { value: "artist_top", label: "Исполнитель сверху, название снизу" },
                      { value: "title_top", label: "Название трека сверху, исполнитель снизу" },
                    ]}
                  />
                </div>

                <label className="settings-checkbox-item">
                  <input
                    type="checkbox"
                    checked={showBitrateBadge}
                    onChange={(e) => onToggleShowBitrateBadge(e.target.checked)}
                    className="settings-checkbox"
                  />
                  <div className="settings-checkbox-text">
                    <span className="settings-label">Показывать битрейт в плейлисте</span>
                    <span className="settings-subtext">Отображает битрейт трека (кбит/с) в списке треков</span>
                  </div>
                </label>
              </div>
            )}

            {/* 3. Plugins Tab */}
            {activeTab === "plugins" && (
              <div className="settings-tab-pane plugins-pane">
                <div className="plugins-toolbar-inline">
                  <label
                    className="plugins-close-toggle"
                    title="Закрывать окно настроек при запуске плагина из этой вкладки"
                  >
                    <span className="plugins-close-toggle-label">Закрывать настройки</span>
                    <span className="plugin-switch">
                      <input
                        type="checkbox"
                        checked={closeSettingsOnPluginOpen}
                        onChange={(e) => {
                          const next = e.target.checked;
                          setCloseSettingsOnPluginOpen(next);
                          invokeSaveSetting("close_settings_on_plugin_open", String(next));
                        }}
                      />
                      <span className="switch-slider" />
                    </span>
                  </label>
                  <button type="button" className="settings-secondary-btn settings-add-plugin-btn" onClick={handleInstallPlugin}>
                    Добавить плагин
                  </button>
                </div>

                {pluginNotice && (
                  <div
                    className={`settings-plugin-notice ${pluginNotice.isError ? "is-error" : ""}`}
                    onClick={() => setPluginNotice(null)}
                    role="button"
                    tabIndex={0}
                    title="Нажмите, чтобы скрыть уведомление"
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        setPluginNotice(null);
                      }
                    }}
                  >
                    {pluginNotice.text}
                  </div>
                )}

                <div className="settings-plugins-scroll">
                  <div className="settings-plugins-list">
                    {loadingPlugins && <div className="settings-empty">Загрузка списка плагинов...</div>}
                    {!loadingPlugins && plugins.length === 0 && (
                      <div className="settings-empty">
                        Плагины не установлены. Нажмите «Добавить плагин» и выберите файл <code>.sfp</code>.
                      </div>
                    )}
                    {!loadingPlugins &&
                      plugins.map((pl) => (
                        <div key={pl.name} className="settings-plugin-card">
                          <div className="settings-plugin-info">
                            <div className="settings-plugin-name-row">
                              <span className="settings-plugin-name">{pl.display_name}</span>
                              <span className="settings-plugin-ver">v{pl.version}</span>
                              {pl.is_packed && (
                                <span className="settings-plugin-packed-badge" title="Зашифрованный однофайловый контейнер">
                                  .sfp
                                </span>
                              )}
                              {pl.author && <span className="settings-plugin-auth">({pl.author})</span>}
                            </div>
                            <div className="settings-plugin-desc">{pl.description || "Без описания"}</div>
                          </div>
                          <div className="settings-plugin-actions">
                            {pl.settings_page && pl.is_enabled && pl.has_ui && (
                              <button
                                type="button"
                                className="settings-plugin-open-btn"
                                onClick={async () => {
                                  const liveAccent =
                                    getComputedStyle(document.documentElement)
                                      .getPropertyValue("--accent-color")
                                      .trim() || accentColor;
                                  await invokeOpenSubwindow(
                                    `plugin-host-${pl.name}`,
                                    pl.display_name || pl.name,
                                    `index.html?window=plugin-host&plugin=${encodeURIComponent(pl.name)}&accent=${encodeURIComponent(liveAccent)}`,
                                    pl.window_width || 960,
                                    pl.window_height || 700
                                  );
                                  if (closeSettingsOnPluginOpen) {
                                    onClose();
                                  }
                                }}
                              >
                                Открыть
                              </button>
                            )}
                            <button
                              type="button"
                              className="settings-plugin-text-btn"
                              onClick={() => handleUpdatePluginItem(pl)}
                              title="Выбрать новый файл .sfp для обновления плагина"
                            >
                              Обновить
                            </button>
                            <button
                              type="button"
                              className="settings-plugin-text-btn is-danger"
                              onClick={() => setConfirmRemovePlugin(pl)}
                              title="Удалить плагин"
                            >
                              Удалить
                            </button>
                            <label className="plugin-switch" title={pl.is_enabled ? "Отключить" : "Включить"}>
                              <input
                                type="checkbox"
                                checked={pl.is_enabled}
                                onChange={() => handleTogglePluginItem(pl)}
                              />
                              <span className="switch-slider" />
                            </label>
                          </div>
                        </div>
                      ))}
                  </div>
                </div>

                <div className="settings-plugins-disclaimer">
                  Ответственность за работоспособность и безопасность плагинов разработчик плеера не несёт — вы устанавливаете и используете их на свой страх и риск.
                </div>

                {confirmRemovePlugin && (
                  <div className="settings-confirm-backdrop" onClick={() => setConfirmRemovePlugin(null)}>
                    <div className="settings-confirm-modal" onClick={(e) => e.stopPropagation()}>
                      <div className="settings-confirm-title">Удалить плагин?</div>
                      <div className="settings-confirm-text">
                        Плагин «{confirmRemovePlugin.display_name}» будет удалён из рабочей папки плеера вместе со своими данными.
                      </div>
                      <div className="settings-confirm-actions">
                        <button
                          type="button"
                          className="settings-secondary-btn"
                          onClick={() => setConfirmRemovePlugin(null)}
                        >
                          Отмена
                        </button>
                        <button
                          type="button"
                          className="settings-danger-btn"
                          onClick={handleConfirmRemovePlugin}
                        >
                          Удалить
                        </button>
                      </div>
                    </div>
                  </div>
                )}
              </div>
            )}

            {/* 4. Web Server Tab */}
            {activeTab === "webserver" && (
              <div className="settings-tab-pane">
                <h4 className="settings-section-title">Удалённое управление по локальной сети</h4>

                <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", gap: "24px" }}>
                  <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: "14px", minWidth: 0 }}>
                    <label className="settings-checkbox-item">
                      <input
                        type="checkbox"
                        checked={webServerEnabled}
                        onChange={(e) => handleToggleWebServer(e.target.checked)}
                        className="settings-checkbox"
                      />
                      <div className="settings-checkbox-text">
                        <span className="settings-label">Веб-сервер (удалённое управление)</span>
                        <span className="settings-subtext">
                          Управление воспроизведением, громкостью и треками через мобильное приложение или браузер
                        </span>
                      </div>
                    </label>

                    <label className="settings-checkbox-item" style={{ opacity: webServerEnabled ? 1 : 0.55 }}>
                      <input
                        type="checkbox"
                        checked={allowRemoteShutdown}
                        disabled={!webServerEnabled}
                        onChange={(e) => handleAllowRemoteShutdownChange(e.target.checked)}
                        className="settings-checkbox"
                      />
                      <div className="settings-checkbox-text">
                        <span className="settings-label">Разрешать удалённое закрытие программы</span>
                        <span className="settings-subtext">Позволяет выключать плеер через мобильный клиент или веб-интерфейс</span>
                      </div>
                    </label>

                    <div className="settings-row">
                      <div className="settings-row-text">
                        <span className="settings-label">Порт (1024–65535)</span>
                        <span className="settings-subtext">По умолчанию 8080</span>
                      </div>
                      {(() => {
                        const pNum = parseInt(portInputStr, 10);
                        const isValid = !isNaN(pNum) && pNum >= 1024 && pNum <= 65535 && !FORBIDDEN_PORTS.includes(pNum);
                        return (
                          <input
                            type="text"
                            inputMode="numeric"
                            value={portInputStr}
                            disabled={!webServerEnabled}
                            onChange={(e) => handleWebServerPortChange(e.target.value.replace(/[^0-9]/g, ""))}
                            className="settings-number-input"
                            style={{
                              width: "90px",
                              textAlign: "center",
                              color: isValid ? undefined : "#ef4444",
                              borderBottomColor: isValid ? undefined : "#ef4444",
                              opacity: webServerEnabled ? 1 : 0.55,
                            }}
                          />
                        );
                      })()}
                    </div>
                  </div>

                  {/* QR Code with Server URL & Port */}
                  {webServerEnabled && qrDataUrl && (
                    <div
                      style={{
                        flexShrink: 0,
                        display: "flex",
                        flexDirection: "column",
                        alignItems: "center",
                        gap: "6px",
                        padding: "10px",
                        background: "var(--sf-card-bg)",
                        border: "var(--sf-card-border)",
                        borderRadius: "var(--sf-radius-md)",
                        boxShadow: "var(--sf-card-shadow)",
                        backdropFilter: "var(--sf-backdrop-blur)",
                      }}
                    >
                      <img
                        src={qrDataUrl}
                        alt={webServerUrl}
                        width={150}
                        height={150}
                        style={{ display: "block" }}
                      />
                      <span style={{ fontSize: "11px", color: "var(--sf-text-muted)", fontFamily: "monospace" }}>
                        {localIp}:{webServerPort}
                      </span>
                    </div>
                  )}
                </div>

                <div className="settings-separator" />

                <h4 className="settings-section-title">Статус веб-сервера</h4>
                <div style={{ background: "var(--sf-card-bg)", padding: "14px", border: "var(--sf-card-border)", borderRadius: "var(--sf-radius-md)", boxShadow: "var(--sf-card-shadow)", display: "flex", flexDirection: "column", gap: "8px" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                    <span style={{ fontSize: "12px", color: "var(--sf-text-muted)" }}>Состояние:</span>
                    <span style={{
                      fontSize: "12px",
                      fontWeight: 700,
                      color: webServerEnabled ? "#22c55e" : "#888",
                      background: webServerEnabled ? "rgba(34, 197, 94, 0.15)" : "rgba(255,255,255,0.05)",
                      padding: "2px 8px",
                      borderRadius: "0"
                    }}>
                      {webServerEnabled ? "● АКТИВЕН" : "ОСТАНОВЛЕН"}
                    </span>
                  </div>

                  <div style={{ display: "flex", alignItems: "center", gap: "10px" }}>
                    <span style={{ fontSize: "12px", color: "#888" }}>Адрес пульта:</span>
                    {webServerEnabled ? (
                      <a
                        href={webServerUrl}
                        onClick={(e) => {
                          e.preventDefault();
                          invokeOpenExternalUrl(webServerUrl);
                        }}
                        title="Открыть пульт во внешнем браузере"
                        style={{
                          color: "var(--accent-color, #fbbf24)",
                          fontSize: "13px",
                          fontWeight: 700,
                          textDecoration: "underline",
                          cursor: "pointer",
                        }}
                      >
                        {webServerUrl}
                      </a>
                    ) : (
                      <span style={{ color: "#555", fontSize: "12px" }}>http://{localIp}:{webServerPort} (включите для запуска)</span>
                    )}
                  </div>

                  <div style={{ fontSize: "11px", color: "#9ca3af", lineHeight: "1.4", marginTop: "2px" }}>
                    Отсканируйте QR-код в мобильном клиенте SonicFlame или откройте указанный адрес в браузере телефона в той же Wi-Fi сети.
                  </div>
                </div>
              </div>
            )}

            {/* 5. System Tab */}
            {activeTab === "system" && (
              <div className="settings-tab-pane">
                <h4 className="settings-section-title">Энергосбережение и Windows</h4>
                <label className="settings-checkbox-item">
                  <input
                    type="checkbox"
                    checked={preventSleep}
                    onChange={(e) => handlePreventSleepChange(e.target.checked)}
                    className="settings-checkbox"
                  />
                  <div className="settings-checkbox-text">
                    <span className="settings-label">Блокировать сон при работающем плеере</span>
                    <span className="settings-subtext">Предотвращает засыпание ПК во время воспроизведения музыки</span>
                  </div>
                </label>

                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Закрывать программу после простоя</span>
                  </div>
                  <CustomSelect
                    value={idleShutdown}
                    onChange={(val) => handleIdleShutdownChange(parseInt(val, 10))}
                    options={[
                      { value: 0, label: "Никогда" },
                      { value: 15, label: "Через 15 минут" },
                      { value: 30, label: "Через 30 минут" },
                      { value: 60, label: "Через 1 час" },
                      { value: 180, label: "Через 3 часа" },
                    ]}
                  />
                </div>

                <div className="settings-separator" />

                <h4 className="settings-section-title">Вывод звука</h4>
                <div className="settings-row">
                  <div className="settings-row-text">
                    <span className="settings-label">Устройство вывода звука</span>
                    <span className="settings-subtext">
                      {audioOutputDevice
                        ? audioDevices.some((d) => d.id === audioOutputDevice)
                          ? "Выбранное устройство активно (при отключении сработает переход на системное)"
                          : "Устройство сейчас не подключено — используется системное до его появления"
                        : (() => {
                            const def = audioDevices.find((d) => d.is_default);
                            return def
                              ? `Системное по умолчанию: ${def.name}`
                              : "Автоматически следует за системным устройством Windows";
                          })()}
                    </span>
                  </div>
                  <div style={{ display: "flex", alignItems: "center", gap: "8px", flexShrink: 0 }}>
                    <CustomSelect
                      value={audioOutputDevice}
                      onOpen={() => refreshAudioDevices(false)}
                      onChange={(val) => handleAudioOutputDeviceChange(String(val))}
                      options={[
                        { value: "", label: "По умолчанию" },
                        ...audioDevices.map((d) => ({ value: d.id, label: d.name })),
                        ...(audioOutputDevice && !audioDevices.some((d) => d.id === audioOutputDevice)
                          ? [{ value: audioOutputDevice, label: `${audioOutputDevice} (не подключено)` }]
                          : []),
                      ]}
                    />
                    <button
                      type="button"
                      className={`settings-rescan-icon-btn ${isRefreshingDevices ? "is-spinning" : ""}`}
                      onClick={() => refreshAudioDevices(true)}
                      disabled={isRefreshingDevices}
                      title="Обновить список аудиоустройств"
                      aria-label="Обновить список аудиоустройств"
                    >
                      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
                        <path d="M21 12a9 9 0 1 1-2.64-6.36" />
                        <polyline points="21 3 21 9 15 9" />
                      </svg>
                    </button>
                  </div>
                </div>

                <div className="settings-separator" />

                <h4 className="settings-section-title">Акустический анализ библиотеки</h4>
                <div style={{ background: "rgba(255, 255, 255, 0.03)", padding: "14px", border: "1px solid rgba(255, 255, 255, 0.08)", display: "flex", flexDirection: "column", gap: "10px" }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <span style={{ fontSize: "13px", color: "#fff", fontWeight: 600 }}>
                      Проанализировано: {analysisStatus?.analyzed_count ?? stats?.analyzed_tracks ?? 0} из {analysisStatus?.total_count ?? stats?.total_tracks ?? 0} треков ({Math.round(analysisStatus?.percent ?? 0)}%)
                    </span>
                    <span
                      className="settings-analysis-status-badge"
                      style={{
                        color: analysisStatus?.is_busy ? "var(--accent-color, #fbbf24)" : "#22c55e",
                      }}
                    >
                      {analysisStatus?.is_busy ? (
                        <>
                          <span className="settings-analysis-spinner" aria-hidden="true" />
                          <span>Выполняется фоновый анализ...</span>
                        </>
                      ) : (
                        "✓ Все треки проанализированы"
                      )}
                    </span>
                  </div>

                  {/* Progress bar with animated firefly while analyzing */}
                  <div className="settings-analysis-track">
                    <div
                      className="settings-analysis-fill"
                      style={{ width: `${analysisStatus?.percent ?? 0}%` }}
                    />
                    {analysisStatus?.is_busy && (
                      <div className="settings-analysis-firefly" aria-hidden="true" />
                    )}
                  </div>

                  <span style={{ fontSize: "11.5px", color: "#888" }}>
                    Акустический спектральный анализ (STFT) извлекает темп (BPM), энергию, спектральный флюс и гармонические профили для мгновенного подбора похожих треков. Выполняется автоматически и непрерывно в фоне.
                  </span>
                </div>

                <div className="settings-separator" />

                <h4 className="settings-section-title">Статистика библиотеки</h4>
                <div className="settings-stats-actions-wrap">
                  <div className="settings-stats-card">
                    <div className="settings-stat-item">
                      <span className="settings-stat-val">{stats?.total_tracks.toLocaleString() ?? "—"}</span>
                      <span className="settings-stat-lbl">Всего треков</span>
                    </div>
                    <div className="settings-stat-item">
                      <span className="settings-stat-val">
                        {stats ? formatBytes(stats.total_size_bytes) : "—"}
                      </span>
                      <span className="settings-stat-lbl">Общий размер</span>
                    </div>
                    <div className="settings-stat-item">
                      <span className="settings-stat-val">{stats?.analyzed_tracks.toLocaleString() ?? "—"}</span>
                      <span className="settings-stat-lbl">Проанализировано STFT</span>
                    </div>
                  </div>

                  <div className="settings-system-actions">
                    <button
                      className="settings-action-btn"
                      onClick={handleStartFullAnalysis}
                    >
                      <span className="settings-action-icon">
                        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                          <path d="M2 12h3l2.5-7 4 14 3.5-10 2.5 3H22" />
                        </svg>
                      </span>
                      <span className="settings-action-text">Полный анализ неразобранных</span>
                    </button>
                    <button
                      className="settings-action-btn"
                      onClick={handleCleanupMissing}
                      disabled={isCleaning}
                    >
                      <span className="settings-action-icon">
                        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                          <ellipse cx="12" cy="5" rx="8" ry="3" />
                          <path d="M4 5v6c0 1.66 3.58 3 8 3s8-1.34 8-3V5" />
                          <path d="M4 11v6c0 1.66 3.58 3 8 3 1.1 0 2.15-.08 3.1-.23" />
                          <path d="M16 19l2 2 4-4" />
                        </svg>
                      </span>
                      <span className="settings-action-text">
                        {isCleaning ? "Проверка..." : "Чистка отсутствующих файлов"}
                      </span>
                    </button>
                    <button
                      className="settings-action-btn"
                      onClick={handleClearCoverCache}
                    >
                      <span className="settings-action-icon">
                        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                          <rect x="3" y="3" width="8" height="8" />
                          <rect x="13" y="3" width="8" height="8" />
                          <rect x="3" y="13" width="8" height="8" />
                          <path d="M14 14l6 6M20 14l-6 6" />
                        </svg>
                      </span>
                      <span className="settings-action-text">
                        Очистить кэш обложек
                        <span className="settings-action-sub">
                          {stats ? formatBytes(stats.cache_size_bytes ?? 0) : "0 Б"}
                        </span>
                      </span>
                    </button>
                    <button
                      className="settings-action-btn danger"
                      onClick={handleResetDatabase}
                      disabled={isScanning || isCleaning}
                    >
                      <span className="settings-action-icon">
                        <svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                          <path d="M3 12a9 9 0 1 0 3-6.7L3 8" />
                          <path d="M3 3v5h5" />
                          <path d="M12 8v5" />
                          <circle cx="12" cy="16.5" r="0.8" fill="currentColor" stroke="none" />
                        </svg>
                      </span>
                      <span className="settings-action-text">
                        {isScanning ? "Индексация..." : "Сброс и переиндексация БД"}
                      </span>
                    </button>
                  </div>
                </div>

                {systemMessage && (
                  <div className="settings-system-notice">
                    <span>{systemMessage}</span>
                    {renderScanProgressBar()}
                  </div>
                )}
              </div>
            )}

            {/* 6. About Tab */}
            {activeTab === "about" && (
              <div className="settings-tab-pane about-pane">
                <div className="about-hero">
                  <div className="about-hero-left">
                    <h2 className="about-title">SonicFlame Player</h2>
                    <div className="about-version-row">
                      <span className="about-version">
                        Версия {stats?.app_version || updateState?.current_version || "0.4.14"} (Native Rust Core Edition)
                      </span>
                      <button
                        type="button"
                        className="about-check-update-btn"
                        onClick={handleManualCheckUpdate}
                        disabled={isCheckingUpdate}
                      >
                        {isCheckingUpdate ? "Проверка..." : "Проверить обновления"}
                      </button>
                    </div>
                    <span
                      className={`about-update-status-text ${!updateStatusText ? "is-empty" : ""}`}
                    >
                      {updateStatusText || "\u00A0"}
                    </span>
                  </div>
                  <img src={appIcon} alt="SonicFlame Player" className="about-app-icon" />
                </div>

                {updateState?.has_update && updateState.available && (
                  <button
                    type="button"
                    className="about-update-banner"
                    onClick={() => {
                      setDownloadError("");
                      setIsUpdateModalOpen(true);
                    }}
                  >
                    <span className="about-update-banner-badge">Новая версия</span>
                    <span className="about-update-banner-text">
                      Доступна <strong>v{updateState.available.version}</strong> — нажмите, чтобы посмотреть описание и скачать
                    </span>
                    <span className="about-update-banner-arrow">→</span>
                  </button>
                )}

                <p className="about-desc">
                  Ультрабыстрый настольный аудиоплеер нового поколения. Построен на высокопроизводительном стеке Rust, аппаратно ускоренном аудиодвижке CPAL + Symphonia, 10-полосном IIR Biquad эквалайзере, безблокировочном SQLite WAL хранилище и современном виртуализированном интерфейсе.
                </p>

                <div className="about-spec-grid">
                  <div className="about-spec-item">
                    <span className="spec-k">Версия приложения</span>
                    <span className="spec-v">{stats?.app_version || "0.4.14"}</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Версия базы данных</span>
                    <span className="spec-v">{stats?.db_version || "v1.2"}</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Размер файла БД на диске</span>
                    <span className="spec-v">{stats?.db_size_bytes !== undefined ? formatBytes(stats.db_size_bytes) : "—"}</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Кэш обложек на диске</span>
                    <span className="spec-v">{stats?.cache_size_bytes !== undefined ? formatBytes(stats.cache_size_bytes) : "0 Б"}</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Общий объем библиотеки</span>
                    <span className="spec-v">{stats?.total_size_bytes !== undefined ? formatBytes(stats.total_size_bytes) : "—"}</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Количество треков</span>
                    <span className="spec-v">{stats?.total_tracks !== undefined ? `${stats.total_tracks} треков` : "—"}</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Аудио ядро</span>
                    <span className="spec-v">CPAL 0.15 + Symphonia (Bit-perfect playback)</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Тегирование</span>
                    <span className="spec-v">Lofty 0.21 (FLAC, MP3, M4A, OGG, OPUS)</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Спектральный анализ</span>
                    <span className="spec-v">RustFFT 6.2 (STFT, Tempo, Energy, Mood)</span>
                  </div>
                  <div className="about-spec-item">
                    <span className="spec-k">Хранилище</span>
                    <span className="spec-v">SQLite 3 (WAL mode, multi-threaded pool)</span>
                  </div>
                </div>

                <div className="about-links">
                  <a
                    href="https://github.com/ramzes-s/SonicFlamePlayer"
                    className="about-repo-link"
                    onClick={(e) => {
                      e.preventDefault();
                      invokeOpenExternalUrl("https://github.com/ramzes-s/SonicFlamePlayer");
                    }}
                    title="Открыть репозиторий проекта на GitHub"
                  >
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                      <path d="M12 2C6.477 2 2 6.484 2 12.017c0 4.425 2.865 8.18 6.839 9.504.5.092.682-.217.682-.483 0-.237-.008-.868-.013-1.703-2.782.605-3.369-1.343-3.369-1.343-.454-1.158-1.11-1.466-1.11-1.466-.908-.62.069-.608.069-.608 1.003.07 1.53 1.032 1.53 1.032.892 1.53 2.341 1.088 2.91.832.092-.647.35-1.088.636-1.338-2.22-.253-4.555-1.113-4.555-4.951 0-1.093.39-1.988 1.029-2.688-.103-.253-.446-1.272.098-2.65 0 0 .84-.27 2.75 1.026A9.564 9.564 0 0 1 12 6.844a9.59 9.59 0 0 1 2.504.337c1.909-1.296 2.747-1.027 2.747-1.027.546 1.379.202 2.398.1 2.651.64.7 1.028 1.595 1.028 2.688 0 3.848-2.339 4.695-4.566 4.943.359.309.678.92.678 1.855 0 1.338-.012 2.419-.012 2.747 0 .268.18.58.688.482A10.02 10.02 0 0 0 22 12.017C22 6.484 17.522 2 12 2Z" />
                    </svg>
                    <span>GitHub проекта</span>
                  </a>
                  <button
                    type="button"
                    className="about-repo-link"
                    onClick={() => {
                      invokeOpenErrorLog().catch((err) => {
                        console.error("Не удалось открыть лог ошибок:", err);
                      });
                    }}
                    title="Открыть журнал ошибок (до 300 последних строк) в редакторе по выбору Windows"
                  >
                    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                      <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                      <polyline points="14 2 14 8 20 8" />
                      <line x1="9" y1="15" x2="15" y2="15" />
                      <line x1="9" y1="11" x2="15" y2="11" />
                    </svg>
                    <span>Лог ошибок</span>
                  </button>
                </div>

                <div className="about-copyright">
                  © 2026 ramzes. Разработано для ценителей безупречного звука и мгновенной скорости.
                </div>
              </div>
            )}
          </div>
        </div>

        {/* Running Bottom Progress Bar for Background Operations */}
        {(isCleaning || isScanning) && (
          <div
            className="settings-running-bar"
            title={isScanning ? "Идёт сканирование и индексация библиотеки..." : "Проверка отсутствующих файлов..."}
          />
        )}
      </div>

      {isUpdateModalOpen &&
        updateState?.available &&
        createPortal(
          <div
            className="update-popup-overlay"
            onClick={() => {
              if (!isDownloadingUpdate) setIsUpdateModalOpen(false);
            }}
          >
            <div className="update-popup-dialog" onClick={(e) => e.stopPropagation()}>
              <div className="update-popup-header">
                <div className="update-popup-title-wrap">
                  <h3 className="update-popup-title">Доступно обновление</h3>
                  <span className="update-popup-version-pill">
                    v{updateState.current_version} → v{updateState.available.version}
                  </span>
                </div>
                <button
                  type="button"
                  className="settings-close-btn"
                  disabled={isDownloadingUpdate}
                  onClick={() => setIsUpdateModalOpen(false)}
                  aria-label="Закрыть"
                >
                  <WindowCloseIcon size={13} />
                </button>
              </div>

              <div className="update-popup-meta">
                <span>{updateState.available.title}</span>
                {updateState.available.published_at && (
                  <span className="update-popup-date">
                    {formatReleaseDate(updateState.available.published_at)}
                  </span>
                )}
              </div>

              <div className="update-popup-notes">
                {updateState.available.notes.trim() || "Описание обновления отсутствует."}
              </div>

              {isDownloadingUpdate && (
                <div className="update-popup-progress-block">
                  <div className="update-popup-progress-info">
                    <span>
                      Скачивание Setup-файла... После завершения плеер закроется и запустит установку.
                    </span>
                    <span>
                      {downloadProgress?.percent !== null && downloadProgress?.percent !== undefined
                        ? `${downloadProgress.percent}%`
                        : downloadProgress
                        ? formatBytes(downloadProgress.downloaded_bytes)
                        : "0%"}
                    </span>
                  </div>
                  <div className="update-popup-progress-track">
                    <div
                      className="update-popup-progress-fill"
                      style={{
                        width: `${
                          downloadProgress?.percent !== null &&
                          downloadProgress?.percent !== undefined
                            ? downloadProgress.percent
                            : 100
                        }%`,
                      }}
                    />
                  </div>
                </div>
              )}

              {downloadError && <div className="update-popup-error">{downloadError}</div>}

              <div className="update-popup-footer">
                <a
                  href={updateState.available.release_url}
                  className="update-popup-github-link"
                  onClick={(e) => {
                    e.preventDefault();
                    invokeOpenExternalUrl(updateState.available!.release_url);
                  }}
                >
                  Открыть на GitHub
                </a>

                <div className="update-popup-actions">
                  <button
                    type="button"
                    className="update-popup-later-btn"
                    disabled={isDownloadingUpdate}
                    onClick={() => setIsUpdateModalOpen(false)}
                  >
                    Позже
                  </button>
                  <button
                    type="button"
                    className="update-popup-install-btn"
                    disabled={!updateState.available.setup_url || isDownloadingUpdate}
                    onClick={handleDownloadAndInstall}
                    title={
                      updateState.available.setup_url
                        ? updateState.available.setup_size
                          ? `Скачать ${updateState.available.setup_name || "Setup"} (${formatBytes(updateState.available.setup_size)}) и установить`
                          : "Скачать Setup и запустить установку"
                        : "Setup-файл не найден в релизе — воспользуйтесь ссылкой на GitHub"
                    }
                  >
                    {isDownloadingUpdate
                      ? "Загрузка..."
                      : updateState.available.setup_size
                      ? `Скачать и установить (${formatBytes(updateState.available.setup_size)})`
                      : "Скачать и установить"}
                  </button>
                </div>
              </div>
            </div>
          </div>,
          document.body
        )}
    </div>
  );
};