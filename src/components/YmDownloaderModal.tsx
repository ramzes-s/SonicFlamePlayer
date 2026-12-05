import React, { useState, useEffect, useRef } from "react";
import {
  YandexMusicIcon,
  WindowCloseIcon,
  SettingsIcon,
} from "../assets/icons";
import {
  YmTrackDto,
  invokeSearchYmTracks,
  invokeGetYmPreviewUrl,
  invokeDownloadYmTrack,
  invokeGetCurrentPlayingTrackInfo,
  invokeGetSessionState,
  invokeGetSetting,
  invokeSaveSetting,
  invokePickFolder,
  invokeGetLibraryFolder,
} from "../utils/audioBridge";
import "./YmDownloaderModal.css";

interface YmDownloaderModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export const YmDownloaderModal: React.FC<YmDownloaderModalProps> = ({
  isOpen,
  onClose,
}) => {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<YmTrackDto[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [downloadingId, setDownloadingId] = useState<string | null>(null);
  const [notification, setNotification] = useState<{ type: "success" | "error"; text: string } | null>(null);
  const [saveFolder, setSaveFolder] = useState<string>("");

  // Preview state
  const [playingPreviewId, setPlayingPreviewId] = useState<string | null>(null);
  const [previewLoadingId, setPreviewLoadingId] = useState<string | null>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);

  // Token settings
  const [showTokenSettings, setShowTokenSettings] = useState(false);
  const [tokenInput, setTokenInput] = useState("");
  const [hasToken, setHasToken] = useState(false);

  useEffect(() => {
    if (isOpen) {
      invokeGetSetting("ym_token").then((t) => {
        if (t && t.trim()) {
          setTokenInput(t);
          setHasToken(true);
        } else {
          setHasToken(false);
        }
      });
      invokeGetLibraryFolder().then((f) => {
        if (f) setSaveFolder(f);
      });
    }
  }, [isOpen]);

  // Clean up preview audio on unmount or close
  useEffect(() => {
    return () => {
      if (audioRef.current) {
        audioRef.current.pause();
        audioRef.current = null;
      }
    };
  }, []);

  if (!isOpen) return null;

  const handlePickFolder = async () => {
    try {
      const folder = await invokePickFolder();
      if (folder) {
        setSaveFolder(folder);
      }
    } catch (e) {
      console.warn("Folder pick error:", e);
    }
  };

  const handleSearch = async () => {
    const q = query.trim();
    if (!q) return;
    setIsLoading(true);
    setNotification(null);
    try {
      const list = await invokeSearchYmTracks(q);
      setResults(list);
      if (list.length === 0) {
        setNotification({ type: "error", text: "По вашему запросу ничего не найдено на Яндекс Музыке" });
      }
    } catch (e: any) {
      setNotification({ type: "error", text: String(e) });
    } finally {
      setIsLoading(false);
    }
  };

  const handleCurrentTrack = async () => {
    try {
      const current = await invokeGetCurrentPlayingTrackInfo();
      if (current && (current.title || current.artist)) {
        const queryText = current.artist && current.title
          ? `${current.artist} - ${current.title}`
          : current.title || current.artist;
        setQuery(queryText);
        return;
      }
      const session = await invokeGetSessionState();
      if (session && session.active_track_filepath) {
        const file = session.active_track_filepath.split(/[/\\]/).pop() || "";
        const stem = file.replace(/\.[^/.]+$/, "");
        setQuery(stem);
      }
    } catch {}
  };

  const togglePreview = async (track: YmTrackDto) => {
    if (playingPreviewId === track.id) {
      if (audioRef.current) {
        audioRef.current.pause();
      }
      setPlayingPreviewId(null);
      return;
    }

    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current = null;
    }

    setPreviewLoadingId(track.id);
    try {
      const streamUrl = await invokeGetYmPreviewUrl(track.id);
      if (!streamUrl) {
        setNotification({ type: "error", text: "Не удалось получить аудиопоток для прослушивания" });
        setPreviewLoadingId(null);
        return;
      }
      const audio = new Audio(streamUrl);
      audioRef.current = audio;
      audio.play().catch((err) => {
        console.warn("Audio preview playback error:", err);
      });
      setPlayingPreviewId(track.id);
      audio.onended = () => {
        setPlayingPreviewId(null);
      };
    } catch (err: any) {
      setNotification({ type: "error", text: `Ошибка воспроизведения предпросмотра: ${err?.message || String(err)}` });
    } finally {
      setPreviewLoadingId(null);
    }
  };

  const handleSaveToken = async () => {
    const trimmed = tokenInput.trim();
    await invokeSaveSetting("ym_token", trimmed);
    setHasToken(Boolean(trimmed));
    setNotification({
      type: "success",
      text: trimmed ? "Токен Яндекс Музыки сохранён!" : "Токен удален (анонимный режим)",
    });
    setShowTokenSettings(false);
  };

  const handleDownload = async (track: YmTrackDto) => {
    setDownloadingId(track.id);
    setNotification(null);
    try {
      const savedPath = await invokeDownloadYmTrack(track.id, saveFolder || undefined);
      setNotification({
        type: "success",
        text: `Сохранено в папку: ${savedPath || saveFolder}`,
      });
    } catch (err: any) {
      setNotification({
        type: "error",
        text: `Ошибка скачивания: ${err?.message || String(err)}`,
      });
    } finally {
      setDownloadingId(null);
    }
  };

  const formatMs = (ms: number) => {
    const totalSec = Math.floor(ms / 1000);
    const m = Math.floor(totalSec / 60);
    const s = Math.floor(totalSec % 60);
    return `${m}:${s < 10 ? "0" : ""}${s}`;
  };

  const handleModalClose = () => {
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current = null;
    }
    setPlayingPreviewId(null);
    onClose();
  };

  return (
    <div className="ym-downloader-modal-overlay" onClick={handleModalClose}>
      <div className="ym-downloader-modal-window" onClick={(e) => e.stopPropagation()}>
        {/* Title bar */}
        <div className="ym-downloader-header" data-tauri-drag-region>
          <div className="ym-downloader-title" data-tauri-drag-region>
            <YandexMusicIcon size={20} color="#f43f5e" />
            <span>Загрузчик Яндекс Музыка</span>
            {hasToken ? (
              <span className="ym-token-badge active" title="Авторизован через токен Яндекс Плюс">ПЛЮС</span>
            ) : (
              <span className="ym-token-badge guest" title="Базовый режим скачивания">ГОСТЬ</span>
            )}
          </div>
          <div className="ym-header-actions">
            <button
              className="ym-settings-toggle-btn"
              onClick={() => setShowTokenSettings((prev) => !prev)}
              title="Настройка токена OAuth"
            >
              <SettingsIcon size={16} />
            </button>
            <button className="ym-downloader-close-btn" onClick={handleModalClose} aria-label="Закрыть">
              <WindowCloseIcon size={14} />
            </button>
          </div>
        </div>

        {/* Folder Destination Bar */}
        <div className="ym-folder-selector-bar">
          <span className="ym-folder-label">Папка сохранения:</span>
          <span className="ym-folder-path" title={saveFolder || "Папка библиотеки"}>
            {saveFolder || "Папка библиотеки по умолчанию"}
          </span>
          <button className="ym-folder-btn" onClick={handlePickFolder} type="button">
            Выбрать папку
          </button>
        </div>

        {/* Token config bar (collapsible) */}
        {showTokenSettings && (
          <div className="ym-token-config-bar">
            <div className="ym-token-info-text">
              Для загрузки треков в Lossless FLAC и максимальном битрейте 320 кбит/с вставьте ваш OAuth токен Яндекс Музыки:
            </div>
            <div className="ym-token-input-row">
              <input
                type="text"
                placeholder="Вставьте токен или OAuth URL..."
                value={tokenInput}
                onChange={(e) => setTokenInput(e.target.value)}
              />
              <button className="ym-token-save-btn" onClick={handleSaveToken}>
                Сохранить
              </button>
            </div>
          </div>
        )}

        {/* Search controls */}
        <div className="ym-downloader-search-bar">
          <input
            type="text"
            className="ym-downloader-search-input"
            placeholder="Поиск треков на Яндекс Музыке..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleSearch();
            }}
            autoFocus
          />
          <button className="ym-downloader-current-track-btn" onClick={handleCurrentTrack} title="Вставить текущий играющий трек">
            Текущий трек
          </button>
          <button className="ym-downloader-search-btn" onClick={handleSearch} disabled={isLoading || !query.trim()}>
            {isLoading ? "Поиск..." : "Найти"}
          </button>
        </div>

        {/* Notification Toast */}
        {notification && (
          <div className={`ym-downloader-notification ${notification.type}`}>
            {notification.text}
          </div>
        )}

        {/* Results Area */}
        <div className="ym-downloader-results-container">
          {isLoading && (
            <div className="ym-downloader-empty-state">
              Поиск треков в каталоге Яндекс Музыки...
            </div>
          )}

          {!isLoading && results.length === 0 && (
            <div className="ym-downloader-empty-state">
              Введите исполнителя или название песни и нажмите «Найти».
            </div>
          )}

          {!isLoading && results.length > 0 && (
            <div className="ym-downloader-track-list">
              {results.map((t) => (
                <div key={t.id} className="ym-downloader-track-card">
                  <div className="ym-downloader-track-cover">
                    {t.cover_url ? (
                      <img src={t.cover_url} alt="" loading="lazy" />
                    ) : (
                      <div className="cover-placeholder" />
                    )}
                  </div>

                  <div className="ym-downloader-track-info">
                    <div className="ym-title-row">
                      <span className="ym-artist">{t.artist}</span>
                      <span className="ym-dash">—</span>
                      <span className="ym-title">{t.title}</span>
                      {t.genre && <span className="ym-genre-badge">{t.genre}</span>}
                    </div>
                    <div className="ym-meta-row">
                      {t.album && <span className="ym-album">{t.album}</span>}
                      {t.year > 0 && <span className="ym-year">{t.year}</span>}
                      <span className="ym-duration">{formatMs(t.duration_ms)}</span>
                    </div>
                  </div>

                  <div className="ym-downloader-track-actions">
                    <button
                      className={`ym-preview-action-btn ${playingPreviewId === t.id ? "playing" : ""}`}
                      onClick={() => togglePreview(t)}
                      disabled={previewLoadingId === t.id}
                      title="Послушать трек перед сохранением"
                    >
                      {previewLoadingId === t.id ? "..." : (playingPreviewId === t.id ? "■ Стоп" : "▶ Послушать")}
                    </button>
                    <button
                      className="ym-downloader-action-btn"
                      onClick={() => handleDownload(t)}
                      disabled={downloadingId === t.id}
                    >
                      {downloadingId === t.id ? "Скачивание..." : "Скачать"}
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
export default YmDownloaderModal;
