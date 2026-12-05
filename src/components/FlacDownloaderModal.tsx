import React, { useState, useEffect, useRef } from "react";
import {
  FlacDownloaderIcon,
  WindowCloseIcon,
  PlayIcon,
  PauseIcon,
} from "../assets/icons";
import {
  DeezerTrackDto,
  invokeSearchDeezerTracks,
  invokeDownloadFlacTrack,
  invokeGetCurrentPlayingTrackInfo,
  invokeGetSessionState,
  invokePickFolder,
  invokeGetLibraryFolder,
} from "../utils/audioBridge";
import "./FlacDownloaderModal.css";

interface FlacDownloaderModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export const FlacDownloaderModal: React.FC<FlacDownloaderModalProps> = ({
  isOpen,
  onClose,
}) => {
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<DeezerTrackDto[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [downloadingId, setDownloadingId] = useState<number | null>(null);
  const [playingPreviewId, setPlayingPreviewId] = useState<number | null>(null);
  const [notification, setNotification] = useState<{ type: "success" | "error"; text: string } | null>(null);
  const [saveFolder, setSaveFolder] = useState<string>("");

  const audioRef = useRef<HTMLAudioElement | null>(null);

  useEffect(() => {
    if (isOpen) {
      invokeGetLibraryFolder().then((f) => {
        if (f) setSaveFolder(f);
      });
    }
  }, [isOpen]);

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
      const list = await invokeSearchDeezerTracks(q);
      setResults(list);
      if (list.length === 0) {
        setNotification({ type: "error", text: "По вашему запросу ничего не найдено" });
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

  const togglePreview = (track: DeezerTrackDto) => {
    if (playingPreviewId === track.id) {
      if (audioRef.current) {
        audioRef.current.pause();
      }
      setPlayingPreviewId(null);
      return;
    }

    if (!track.preview_url) {
      setNotification({ type: "error", text: "Предпрослушивание недоступно для этого трека" });
      return;
    }

    if (audioRef.current) {
      audioRef.current.pause();
    }

    const audio = new Audio(track.preview_url);
    audioRef.current = audio;
    audio.play().catch((err) => {
      console.warn("Audio preview error:", err);
    });
    setPlayingPreviewId(track.id);

    audio.onended = () => {
      setPlayingPreviewId(null);
    };
  };

  const handleDownload = async (track: DeezerTrackDto) => {
    setDownloadingId(track.id);
    setNotification(null);
    try {
      const savedPath = await invokeDownloadFlacTrack(
        track.id,
        track.title,
        track.artist,
        track.album,
        track.cover_url,
        track.preview_url,
        saveFolder || undefined
      );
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

  const formatSec = (sec: number) => {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s < 10 ? "0" : ""}${s}`;
  };

  return (
    <div className="downloader-modal-overlay" onClick={onClose}>
      <div className="downloader-modal-window" onClick={(e) => e.stopPropagation()}>
        {/* Title bar */}
        <div className="downloader-header" data-tauri-drag-region>
          <div className="downloader-title" data-tauri-drag-region>
            <FlacDownloaderIcon size={20} color="var(--accent-color, #fbbf24)" />
            <span>Загрузчик музыки FLAC (Deezer)</span>
          </div>
          <button className="downloader-close-btn" onClick={onClose} aria-label="Закрыть">
            <WindowCloseIcon size={14} />
          </button>
        </div>

        {/* Folder Destination Bar */}
        <div className="flac-folder-selector-bar">
          <span className="flac-folder-label">Папка сохранения:</span>
          <span className="flac-folder-path" title={saveFolder || "Папка библиотеки"}>
            {saveFolder || "Папка библиотеки по умолчанию"}
          </span>
          <button className="flac-folder-btn" onClick={handlePickFolder} type="button">
            Выбрать папку
          </button>
        </div>

        {/* Search controls */}
        <div className="downloader-search-bar">
          <input
            type="text"
            className="downloader-search-input"
            placeholder="Поиск треков на Deezer / FLAC..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleSearch();
            }}
            autoFocus
          />
          <button className="downloader-current-track-btn" onClick={handleCurrentTrack} title="Вставить текущий играющий трек">
            Текущий трек
          </button>
          <button className="downloader-search-btn" onClick={handleSearch} disabled={isLoading || !query.trim()}>
            {isLoading ? "Поиск..." : "Найти"}
          </button>
        </div>

        {/* Notification Toast */}
        {notification && (
          <div className={`downloader-notification ${notification.type}`}>
            {notification.text}
          </div>
        )}

        {/* Results Area */}
        <div className="downloader-results-container">
          {isLoading && (
            <div className="downloader-empty-state">
              Поиск треков на серверах Deezer...
            </div>
          )}

          {!isLoading && results.length === 0 && (
            <div className="downloader-empty-state">
              Введите исполнителя или название песни и нажмите «Найти».
            </div>
          )}

          {!isLoading && results.length > 0 && (
            <div className="downloader-track-list">
              {results.map((t) => (
                <div key={t.id} className="downloader-track-card">
                  <div className="downloader-track-cover">
                    {t.cover_url ? (
                      <img src={t.cover_url} alt="" loading="lazy" />
                    ) : (
                      <div className="cover-placeholder" />
                    )}
                    <button
                      className={`downloader-preview-btn ${playingPreviewId === t.id ? "playing" : ""}`}
                      onClick={() => togglePreview(t)}
                      title={playingPreviewId === t.id ? "Остановить предпрослушивание" : "Предпрослушивание"}
                    >
                      {playingPreviewId === t.id ? <PauseIcon size={16} /> : <PlayIcon size={16} />}
                    </button>
                  </div>

                  <div className="downloader-track-info">
                    <div className="track-title-row">
                      <span className="track-artist">{t.artist}</span>
                      <span className="track-dash">—</span>
                      <span className="track-title">{t.title}</span>
                      <span className="track-flac-badge">FLAC</span>
                    </div>
                    <div className="track-meta-row">
                      {t.album && <span className="track-album">{t.album}</span>}
                      <span className="track-duration">{formatSec(t.duration)}</span>
                    </div>
                  </div>

                  <div className="downloader-track-actions">
                    <button
                      className="downloader-action-btn"
                      onClick={() => handleDownload(t)}
                      disabled={downloadingId === t.id}
                    >
                      {downloadingId === t.id ? "Загрузка..." : "Скачать во FLAC"}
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
export default FlacDownloaderModal;
