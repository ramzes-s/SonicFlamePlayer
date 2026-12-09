import React, { useState, useEffect, useLayoutEffect, useCallback, useRef, useMemo } from "react";
import { createPortal } from "react-dom";
import { WindowCloseIcon, CrownIcon } from "../assets/icons";
import {
  computeDropdownPlacement,
  DropdownPlacement,
} from "../utils/dropdownPosition";
import {
  invokeGetTrackTags,
  invokeSaveTrackTags,
  invokePickCoverImage,
  invokeRenameTrackFile,
  invokeDeleteTrack,
  invokeOpenSubwindow,
  invokeCloseSubwindow,
  invokeGetAllGenres,
  TrackTagsDto,
  OnlineTrackSearchResult,
} from "../utils/audioBridge";
import { listen } from "@tauri-apps/api/event";
import "./TagEditorModal.css";

const STANDARD_GENRES: string[] = [
  "Рок",
  "Хэви Метал",
  "Метал",
  "Хард Рок",
  "Альтернатива",
  "Альтернативный рок",
  "Поп",
  "Поп-рок",
  "Электронная",
  "Танцевальная",
  "Транс",
  "Хаус",
  "Техно",
  "Драм-н-бейс",
  "Дабстеп",
  "Эмбиент",
  "Рэп",
  "Хип-хоп",
  "Инди",
  "Панк",
  "Панк Рок",
  "Хардкор",
  "Ска",
  "Фанк",
  "Соул",
  "Джаз",
  "Блюз",
  "Кантри",
  "Фолк",
  "Классика",
  "Саундтрек",
  "Инструментальная",
  "Вокал",
  "Диско",
  "Латина",
  "Регги",
  "Эмо",
  "Нью-Вейв",
  "Прогрессив",
  "Легкая музыка",
  "Этническая",
  "Русский рок",
  "Rock",
  "Pop",
  "Electronic",
  "Alternative",
  "Metal",
  "Heavy Metal",
  "Hard Rock",
  "Pop Rock",
  "Alternative Rock",
  "Hip-Hop",
  "Rap",
  "Dance",
  "House",
  "Techno",
  "Trance",
  "Drum & Bass",
  "Dubstep",
  "Ambient",
  "Indie",
  "Punk",
  "Jazz",
  "Blues",
  "Classical",
  "Country",
  "Folk",
  "Soul",
  "Funk",
  "Reggae",
  "Soundtrack",
  "Instrumental",
];

export function parseGenreList(raw: string): string[] {
  if (!raw) return [];
  const res: string[] = [];
  const seen = new Set<string>();
  for (const part of raw.split(/[;:/,\0]+/)) {
    const t = part.trim();
    if (!t) continue;
    const low = t.toLowerCase();
    if (low === "unknown" || low === "unknown genre") continue;
    if (!seen.has(low)) {
      seen.add(low);
      res.push(t);
    }
  }
  if (res.length > 1) {
    return res.filter((g) => g.toLowerCase() !== "other");
  }
  return res;
}

export function addGenresToExisting(existingRaw: string, incomingRaw: string): string[] {
  const existing = parseGenreList(existingRaw).filter((g) => g.toLowerCase() !== "other");
  const incoming = parseGenreList(incomingRaw).filter((g) => g.toLowerCase() !== "other");
  const seen = new Set(existing.map((g) => g.toLowerCase()));
  const merged = [...existing];
  for (const g of incoming) {
    const low = g.toLowerCase();
    if (!seen.has(low)) {
      seen.add(low);
      merged.push(g);
    }
  }
  return merged.length > 0 ? merged : parseGenreList(existingRaw);
}

interface TagEditorModalProps {
  isOpen: boolean;
  filePath: string;
  onClose: () => void;
  onSaved?: (updatedTags: TrackTagsDto) => void;
  onDeleted?: (deletedFilePath: string) => void;
  onMoved?: (oldFilePath: string, newFilePath: string) => void;
}

export const TagEditorModal: React.FC<TagEditorModalProps> = ({
  isOpen,
  filePath,
  onClose,
  onSaved,
  onDeleted,
  onMoved,
}) => {
  const [currentFilePath, setCurrentFilePath] = useState<string>(filePath);
  const [tags, setTags] = useState<TrackTagsDto | null>(null);
  const [loading, setLoading] = useState<boolean>(true);
  const [saving, setSaving] = useState<boolean>(false);
  const [errorMessage, setErrorMessage] = useState<string>("");
  const [successMessage, setSuccessMessage] = useState<string>("");

  // File renaming & path info state
  const [fileNameWithoutExt, setFileNameWithoutExt] = useState<string>("");
  const [initialFileNameWithoutExt, setInitialFileNameWithoutExt] = useState<string>("");

  // Delete confirmation modal state
  const [showDeleteConfirm, setShowDeleteConfirm] = useState<boolean>(false);

  // Genre dropdown & library genres state
  const [isGenrePickerOpen, setIsGenrePickerOpen] = useState<boolean>(false);
  const [genreSearchInput, setGenreSearchInput] = useState<string>("");
  const [libraryGenres, setLibraryGenres] = useState<string[]>([]);
  const [genreDropdownPlacement, setGenreDropdownPlacement] = useState<DropdownPlacement | null>(null);
  const genrePickerRef = useRef<HTMLDivElement | null>(null);
  const genreDropdownRef = useRef<HTMLDivElement | null>(null);

  const updateGenreDropdownPlacement = useCallback(() => {
    const el = genrePickerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    setGenreDropdownPlacement(computeDropdownPlacement(rect, 260, 260, 255));
  }, []);

  useEffect(() => {
    invokeGetAllGenres().then((list) => {
      if (Array.isArray(list)) setLibraryGenres(list);
    });
  }, []);

  useLayoutEffect(() => {
    if (!isGenrePickerOpen) {
      setGenreDropdownPlacement(null);
      return;
    }
    updateGenreDropdownPlacement();
  }, [isGenrePickerOpen, updateGenreDropdownPlacement]);

  useEffect(() => {
    if (!isGenrePickerOpen) return;
    const handleOutside = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        genrePickerRef.current &&
        !genrePickerRef.current.contains(target) &&
        (!genreDropdownRef.current || !genreDropdownRef.current.contains(target))
      ) {
        setIsGenrePickerOpen(false);
      }
    };
    const handleScroll = (e: Event) => {
      if (genreDropdownRef.current && genreDropdownRef.current.contains(e.target as Node)) {
        return;
      }
      updateGenreDropdownPlacement();
    };
    document.addEventListener("mousedown", handleOutside);
    window.addEventListener("scroll", handleScroll, true);
    window.addEventListener("resize", updateGenreDropdownPlacement);
    return () => {
      document.removeEventListener("mousedown", handleOutside);
      window.removeEventListener("scroll", handleScroll, true);
      window.removeEventListener("resize", updateGenreDropdownPlacement);
    };
  }, [isGenrePickerOpen, updateGenreDropdownPlacement]);

  // Close all child subwindows when track changes or component unmounts
  useEffect(() => {
    return () => {
      invokeCloseSubwindow("cover-search-window");
      invokeCloseSubwindow("track-search-window");
      invokeCloseSubwindow("move-folder-window");
    };
  }, []);

  useEffect(() => {
    invokeCloseSubwindow("cover-search-window");
    invokeCloseSubwindow("track-search-window");
    invokeCloseSubwindow("move-folder-window");

    setCurrentFilePath(filePath);
    const base = filePath.split(/[/\\]/).pop() || "";
    const dotIdx = base.lastIndexOf(".");
    const nameNoExt = dotIdx !== -1 ? base.substring(0, dotIdx) : base;
    setFileNameWithoutExt(nameNoExt);
    setInitialFileNameWithoutExt(nameNoExt);
  }, [filePath]);

  // Listen to IPC events from child subwindows (Cover Search, Track Search, Move Folder)
  useEffect(() => {
    let unlistenCover: (() => void) | undefined;
    let unlistenMeta: (() => void) | undefined;
    let unlistenMove: (() => void) | undefined;

    listen<{ artworkUrl: string }>("tag-editor-apply-cover", async (e) => {
      const artworkUrl = e.payload?.artworkUrl;
      if (!artworkUrl) return;

      if (artworkUrl.startsWith("https://") || artworkUrl.startsWith("http://")) {
        try {
          const resp = await fetch(artworkUrl);
          const blob = await resp.blob();
          const reader = new FileReader();
          reader.onloadend = () => {
            const b64 = reader.result as string;
            setTags((prev) => (prev ? { ...prev, cover_base64: b64 } : prev));
            setSuccessMessage("Обложка успешно загружена и применена!");
          };
          reader.readAsDataURL(blob);
          return;
        } catch (err) {
          console.warn("Failed to convert artworkUrl to blob:", err);
        }
      }
      setTags((prev) => (prev ? { ...prev, cover_base64: artworkUrl } : prev));
      setSuccessMessage("Обложка успешно применена!");
    }).then((fn) => { unlistenCover = fn; });

    listen<{ item: OnlineTrackSearchResult }>("tag-editor-apply-metadata", async (e) => {
      const item = e.payload?.item;
      if (!item) return;

      if (item.artwork_url && (item.artwork_url.startsWith("https://") || item.artwork_url.startsWith("http://"))) {
        try {
          const resp = await fetch(item.artwork_url);
          const blob = await resp.blob();
          const reader = new FileReader();
          reader.onloadend = () => {
            const b64 = reader.result as string;
            setTags((prev) =>
              prev
                ? {
                    ...prev,
                    title: item.title || prev.title,
                    artist: item.artist || prev.artist,
                    album: item.album || prev.album,
                    genre: item.genre ? addGenresToExisting(prev.genre, item.genre).join("; ") : prev.genre,
                    year: item.year ?? prev.year,
                    track_number: item.track_number ?? prev.track_number,
                    cover_base64: b64,
                  }
                : prev
            );
            setSuccessMessage("Данные трека и обложка применены!");
          };
          reader.readAsDataURL(blob);
          return;
        } catch (err) {
          console.warn("Failed to fetch artwork blob:", err);
        }
      }

      setTags((prev) =>
        prev
          ? {
              ...prev,
              title: item.title || prev.title,
              artist: item.artist || prev.artist,
              album: item.album || prev.album,
              genre: item.genre ? addGenresToExisting(prev.genre, item.genre).join("; ") : prev.genre,
              year: item.year ?? prev.year,
              track_number: item.track_number ?? prev.track_number,
              cover_base64: item.artwork_url || prev.cover_base64,
            }
          : prev
      );
      setSuccessMessage("Данные трека применены из онлайн-поиска!");
    }).then((fn) => { unlistenMeta = fn; });

    listen<{ oldPath: string; newPath: string; targetFolder: string }>(
      "tag-editor-move-folder-selected",
      (e) => {
        const { oldPath, newPath, targetFolder } = e.payload;
        if (newPath) {
          setCurrentFilePath(newPath);
          const base = newPath.split(/[/\\]/).pop() || "";
          const dotIdx = base.lastIndexOf(".");
          const nameNoExt = dotIdx !== -1 ? base.substring(0, dotIdx) : base;
          setFileNameWithoutExt(nameNoExt);
          setInitialFileNameWithoutExt(nameNoExt);
          setSuccessMessage(`Файл успешно перемещён в: ${targetFolder}`);
          if (onMoved) {
            onMoved(oldPath, newPath);
          }
        }
      }
    ).then((fn) => { unlistenMove = fn; });

    return () => {
      if (unlistenCover) unlistenCover();
      if (unlistenMeta) unlistenMeta();
      if (unlistenMove) unlistenMove();
    };
  }, [onMoved]);

  useEffect(() => {
    if (isOpen && currentFilePath) {
      setLoading(true);
      setErrorMessage("");
      setSuccessMessage("");
      invokeGetTrackTags(currentFilePath)
        .then((data) => {
          setTags(data);
          setLoading(false);
        })
        .catch((err) => {
          setErrorMessage(`Не удалось прочитать теги: ${err}`);
          setLoading(false);
        });
    }
  }, [isOpen, currentFilePath]);

  const currentGenres = useMemo(() => {
    return tags ? parseGenreList(tags.genre) : [];
  }, [tags?.genre]);

  const allAvailableGenres = useMemo(() => {
    const combined: string[] = [];
    const seen = new Set<string>();
    const activeLower = new Set(currentGenres.map((g) => g.toLowerCase()));
    const q = genreSearchInput.trim().toLowerCase();

    for (const g of [...STANDARD_GENRES, ...libraryGenres]) {
      const t = g.trim();
      if (!t) continue;
      const low = t.toLowerCase();
      if (low === "other" || low === "unknown" || low === "unknown genre") continue;
      if (activeLower.has(low)) continue;
      if (q && !low.includes(q)) continue;
      if (!seen.has(low)) {
        seen.add(low);
        combined.push(t);
      }
    }
    return combined;
  }, [currentGenres, libraryGenres, genreSearchInput]);

  if (!isOpen) return null;

  const handleAddGenre = (genreName: string) => {
    const trimmed = genreName.trim();
    if (!trimmed || !tags) return;
    const updatedList = addGenresToExisting(tags.genre, trimmed);
    setTags({ ...tags, genre: updatedList.join("; ") });
    setGenreSearchInput("");
    setIsGenrePickerOpen(false);
  };

  const handleRemoveGenre = (genreToRemove: string) => {
    if (!tags) return;
    const remaining = parseGenreList(tags.genre).filter(
      (g) => g.toLowerCase() !== genreToRemove.toLowerCase()
    );
    setTags({ ...tags, genre: remaining.join("; ") });
  };

  // Helper to parse filename into artist and title by dash separators
  const parseFileName = (name: string) => {
    const match = name.match(/^(.*?)\s*[\u2010\u2012\u2013\u2014\u2015\-]\s*(.*)$/);
    if (match) {
      return {
        artist: match[1].trim(),
        title: match[2].trim(),
      };
    }
    return {
      artist: "",
      title: name.trim(),
    };
  };

  const handleFillArtistFromName = () => {
    const parsed = parseFileName(fileNameWithoutExt);
    if (tags) {
      setTags({ ...tags, artist: parsed.artist || parsed.title });
    }
  };

  const handleFillTitleFromName = () => {
    const parsed = parseFileName(fileNameWithoutExt);
    if (tags) {
      setTags({ ...tags, title: parsed.title || parsed.artist });
    }
  };

  const handleNameFromTags = () => {
    if (!tags) return;
    let proposed = "";
    if (tags.artist?.trim() && tags.title?.trim()) {
      proposed = `${tags.artist.trim()} - ${tags.title.trim()}`;
    } else if (tags.title?.trim()) {
      proposed = tags.title.trim();
    } else if (tags.artist?.trim()) {
      proposed = tags.artist.trim();
    }
    // Clean forbidden Windows chars: \ / : * ? " < > |
    proposed = proposed.replace(/[\\/:*?"<>|]/g, "_").trim();
    if (proposed) {
      setFileNameWithoutExt(proposed);
    }
  };

  const handleSave = async () => {
    if (!tags) return;
    setSaving(true);
    setErrorMessage("");
    setSuccessMessage("");
    let workingPath = currentFilePath;

    // Check if filename was changed by user
    const trimmedName = fileNameWithoutExt.trim();
    if (trimmedName && trimmedName !== initialFileNameWithoutExt) {
      try {
        const newPath = await invokeRenameTrackFile(currentFilePath, trimmedName);
        workingPath = newPath;
        setCurrentFilePath(newPath);
        setInitialFileNameWithoutExt(trimmedName);
        if (onMoved) {
          onMoved(currentFilePath, newPath);
        }
      } catch (renameErr) {
        setErrorMessage(`Ошибка переименования: ${renameErr}`);
        setSaving(false);
        return;
      }
    }

    try {
      const normalizedGenres = parseGenreList(tags.genre);
      const finalGenre = normalizedGenres.length > 0 ? normalizedGenres.join("; ") : "Other";
      const tagsToSave: TrackTagsDto = {
        ...tags,
        filepath: workingPath,
        genre: finalGenre,
        comment: tags.comment !== undefined && tags.comment !== null ? tags.comment : "",
      };
      await invokeSaveTrackTags(workingPath, tagsToSave);
      setSaving(false);
      setSuccessMessage("Теги и файл успешно сохранены!");
      if (onSaved) onSaved(tagsToSave);
      setTimeout(() => {
        onClose();
      }, 500);
    } catch (err) {
      setErrorMessage(`Ошибка сохранения тегов: ${err}`);
      setSaving(false);
    }
  };

  // Pick cover image from disk (defaults to track's directory)
  const handlePickCoverFromDisk = async () => {
    const dir = currentFilePath ? currentFilePath.replace(/[/\\][^/\\]*$/, "") : undefined;
    const dataUrl = await invokePickCoverImage(dir);
    if (dataUrl && tags) {
      setTags({ ...tags, cover_base64: dataUrl });
      setSuccessMessage("Обложка загружена с диска!");
    }
  };

  // Open online covers search child subwindow
  const handleOpenSearchCovers = () => {
    const q = `${tags?.artist || ""} ${tags?.album || tags?.title || ""}`.trim();
    invokeOpenSubwindow(
      "cover-search-window",
      "Поиск обложки онлайн (iTunes & Deezer)",
      `index.html?window=cover-search&query=${encodeURIComponent(q)}`,
      720,
      560
    );
  };

  // Open online metadata search child subwindow
  const handleOpenSearchMetadata = () => {
    const artist = tags?.artist || "";
    const title = tags?.title || "";
    const album = tags?.album || "";
    const duration = tags?.duration_seconds
      ? `${Math.floor(tags.duration_seconds / 60)}:${String(Math.floor(tags.duration_seconds % 60)).padStart(2, "0")}`
      : "";
    invokeOpenSubwindow(
      "track-search-window",
      "Поиск данных трека онлайн",
      `index.html?window=track-search&artist=${encodeURIComponent(artist)}&title=${encodeURIComponent(title)}&album=${encodeURIComponent(album)}&duration=${encodeURIComponent(duration)}`,
      820,
      600
    );
  };

  // Open Move Folder child subwindow
  const handleOpenMoveFolderModal = () => {
    setErrorMessage("");
    setSuccessMessage("");
    const currentFolder = currentFilePath.split(/[/\\]/).slice(0, -1).join("\\");
    invokeOpenSubwindow(
      "move-folder-window",
      "Перемещение трека: выберите папку библиотеки",
      `index.html?window=move-folder&filepath=${encodeURIComponent(currentFilePath)}&folder=${encodeURIComponent(currentFolder)}`,
      780,
      560
    );
  };

  // Delete track
  const handleConfirmDelete = async () => {
    setShowDeleteConfirm(false);
    try {
      await invokeDeleteTrack(currentFilePath);
      if (onDeleted) onDeleted(currentFilePath);
      onClose();
    } catch (err) {
      setErrorMessage(`Ошибка удаления файла: ${err}`);
    }
  };

  const handleBackdropClick = (e: React.MouseEvent) => {
    const isStandalone = typeof window !== "undefined" && (Boolean((window as any).__SUBWINDOW_LABEL__) || window.location.search.includes("window="));
    if (isStandalone) {
      return;
    }
    if (e.target === e.currentTarget) {
      onClose();
    }
  };

  return (
    <div className="modal-backdrop" onClick={handleBackdropClick}>
      <div className="tag-modal" onClick={(e) => e.stopPropagation()}>
        {/* Header: Title on left, Tech Badges & Close Button on right */}
        <div className="tag-modal-header" data-tauri-drag-region>
          <div className="tag-title-row" data-tauri-drag-region>
            <h3 className="tag-title" data-tauri-drag-region>Редактор тегов и управление треком</h3>

            <div className="tag-header-right" data-tauri-drag-region>
              {tags && (
                <div className="tag-badges-bar" data-tauri-drag-region>
                  {tags.is_lossless ? (
                    <div className="tech-badge lossless" title="Lossless Audio (FLAC/WAV)">
                      <CrownIcon size={13} color="#fbbf24" />
                      <span>Lossless</span>
                    </div>
                  ) : (
                    <div className="tech-badge format" title={`Формат аудио: ${tags.format}`}>
                      <span>{tags.format || "MP3"}</span>
                    </div>
                  )}

                  {(tags.bitrate ?? 0) > 0 && (
                    <div className="tech-badge">
                      <span>{Math.round(tags.bitrate!)} kbps</span>
                    </div>
                  )}

                  {(tags.sample_rate ?? 0) > 0 && (
                    <div className="tech-badge">
                      <span>{(tags.sample_rate! / 1000).toFixed(1)} kHz</span>
                    </div>
                  )}

                  <div className="tech-badge">
                    <span>{(tags.file_size_bytes / (1024 * 1024)).toFixed(1)} MB</span>
                  </div>

                  <div className="tech-badge">
                    <span>
                      {Math.floor(tags.duration_seconds / 60)}:
                      {String(Math.floor(tags.duration_seconds % 60)).padStart(2, "0")}
                    </span>
                  </div>
                </div>
              )}

              <button className="tag-close-btn" onClick={onClose} title="Закрыть">
                <WindowCloseIcon size={12} />
              </button>
            </div>
          </div>
        </div>

        {/* Body Form */}
        {loading ? (
          <div className="tag-loading-box">
            <span>Загрузка метаданных аудио...</span>
          </div>
        ) : tags ? (
          <div className="tag-modal-body">
            {/* Left Column: Cover & Online Search buttons */}
            <div className="tag-cover-col">
              <div className="tag-cover-preview">
                {tags.cover_base64 ? (
                  <img src={tags.cover_base64} alt="Обложка трека" className="tag-cover-img" />
                ) : (
                  <div className="tag-cover-placeholder">Нет обложки</div>
                )}
              </div>

              <button
                type="button"
                className="tag-action-btn-col"
                onClick={handlePickCoverFromDisk}
                title="Выбрать обложку из файлов на диске (открывает папку с треком)"
              >
                Загрузить обложку
              </button>

              <button
                type="button"
                className="tag-action-btn-col"
                onClick={handleOpenSearchCovers}
                title="Поиск обложки высокого разрешения в интернете"
              >
                Поиск обложки...
              </button>

              <button
                type="button"
                className="tag-action-btn-col"
                onClick={handleOpenSearchMetadata}
                title="Поиск информации и тегов в iTunes и Deezer"
              >
                Поиск данных...
              </button>
            </div>

            {/* Right: Tag Inputs Form */}
            <div className="tag-inputs-col">
              <div className="tag-field-row">
                <div className="tag-lbl-row">
                  <label className="tag-lbl">Исполнитель:</label>
                  {!tags.artist?.trim() && (
                    <button
                      type="button"
                      className="tag-from-fn-btn"
                      onClick={handleFillArtistFromName}
                      title="Вставить исполнителя из имени файла"
                    >
                      Из имени файла
                    </button>
                  )}
                </div>
                <input
                  type="text"
                  value={tags.artist}
                  onChange={(e) => setTags({ ...tags, artist: e.target.value })}
                  className="tag-input"
                />
              </div>

              <div className="tag-field-row">
                <div className="tag-lbl-row">
                  <label className="tag-lbl">Название:</label>
                  {!tags.title?.trim() && (
                    <button
                      type="button"
                      className="tag-from-fn-btn"
                      onClick={handleFillTitleFromName}
                      title="Вставить название из имени файла"
                    >
                      Из имени файла
                    </button>
                  )}
                </div>
                <input
                  type="text"
                  value={tags.title}
                  onChange={(e) => setTags({ ...tags, title: e.target.value })}
                  className="tag-input"
                />
              </div>

              <div className="tag-field-row">
                <label className="tag-lbl">Альбом:</label>
                <input
                  type="text"
                  value={tags.album}
                  onChange={(e) => setTags({ ...tags, album: e.target.value })}
                  className="tag-input"
                />
              </div>

              <div className="tag-field-row tag-genre-field-row">
                <label className="tag-lbl">Жанр:</label>
                <div className="tag-genre-editor" ref={genrePickerRef}>
                  <div className="tag-genre-add-wrapper">
                    <button
                      type="button"
                      className="tag-add-genre-btn"
                      onClick={() => setIsGenrePickerOpen((prev) => !prev)}
                      title="Добавить жанр из списка или ввести свой"
                    >
                      + Добавить жанр
                    </button>

                    {isGenrePickerOpen && genreDropdownPlacement && createPortal(
                      <div
                        ref={genreDropdownRef}
                        className="tag-genre-dropdown"
                        style={{
                          left: `${genreDropdownPlacement.left}px`,
                          width: `${genreDropdownPlacement.width}px`,
                          maxHeight: `${genreDropdownPlacement.maxHeight}px`,
                          ...(genreDropdownPlacement.openUpwards
                            ? { bottom: `${genreDropdownPlacement.bottom}px` }
                            : { top: `${genreDropdownPlacement.top}px` }),
                        }}
                        onClick={(e) => e.stopPropagation()}
                      >
                        <div className="tag-genre-dropdown-search">
                          <input
                            type="text"
                            value={genreSearchInput}
                            onChange={(e) => setGenreSearchInput(e.target.value)}
                            onKeyDown={(e) => {
                              if (e.key === "Enter" && genreSearchInput.trim()) {
                                e.preventDefault();
                                handleAddGenre(genreSearchInput.trim());
                              } else if (e.key === "Escape") {
                                e.stopPropagation();
                                setIsGenrePickerOpen(false);
                              }
                            }}
                            placeholder="Поиск или свой жанр..."
                            className="tag-genre-search-input"
                            autoFocus
                          />
                          {genreSearchInput.trim() &&
                            !allAvailableGenres.some(
                              (g) => g.toLowerCase() === genreSearchInput.trim().toLowerCase()
                            ) && (
                              <button
                                type="button"
                                className="tag-genre-custom-add-btn"
                                onClick={() => handleAddGenre(genreSearchInput.trim())}
                                title={`Добавить «${genreSearchInput.trim()}»`}
                              >
                                + Добавить
                              </button>
                            )}
                        </div>
                        <div className="tag-genre-dropdown-list">
                          {allAvailableGenres.length === 0 ? (
                            <div className="tag-genre-dropdown-empty">
                              {genreSearchInput.trim()
                                ? "Нажмите Enter, чтобы добавить свой жанр"
                                : "Все доступные жанры уже добавлены"}
                            </div>
                          ) : (
                            allAvailableGenres.map((g) => (
                              <button
                                key={g}
                                type="button"
                                className="tag-genre-dropdown-item"
                                onClick={() => handleAddGenre(g)}
                              >
                                {g}
                              </button>
                            ))
                          )}
                        </div>
                      </div>,
                      document.body
                    )}
                  </div>

                  {currentGenres.map((genreItem) => (
                    <button
                      key={genreItem}
                      type="button"
                      className="tag-genre-pill"
                      onClick={() => handleRemoveGenre(genreItem)}
                      title={`Удалить жанр «${genreItem}»`}
                    >
                      <span className="tag-genre-pill-x">×</span>
                      <span>{genreItem}</span>
                    </button>
                  ))}
                </div>
              </div>

              <div className="tag-field-row">
                <label className="tag-lbl">Трек №, Год:</label>
                <div className="tag-inline-inputs">
                  <input
                    type="number"
                    placeholder="Номер трека (№)"
                    value={tags.track_number ?? ""}
                    onChange={(e) =>
                      setTags({
                        ...tags,
                        track_number: e.target.value ? parseInt(e.target.value, 10) : undefined,
                      })
                    }
                    className="tag-input number"
                    title="Номер трека в альбоме"
                  />
                  <input
                    type="number"
                    placeholder="Год выпуска"
                    value={tags.year ?? ""}
                    onChange={(e) =>
                      setTags({
                        ...tags,
                        year: e.target.value ? parseInt(e.target.value, 10) : undefined,
                      })
                    }
                    className="tag-input year"
                    title="Год выпуска"
                  />
                </div>
              </div>

              <div className="tag-field-row">
                <label className="tag-lbl">Комментарий:</label>
                <input
                  type="text"
                  placeholder="Комментарий к треку..."
                  value={tags.comment ?? ""}
                  onChange={(e) => setTags({ ...tags, comment: e.target.value })}
                  className="tag-input"
                />
              </div>

              {/* File Name Row — moved to bottom */}
              <div className="tag-field-row">
                <label className="tag-lbl">Имя файла:</label>
                <div className="tag-filename-wrapper">
                  <input
                    type="text"
                    value={fileNameWithoutExt}
                    onChange={(e) => setFileNameWithoutExt(e.target.value)}
                    className="tag-input filename-input"
                    placeholder="Имя файла без расширения"
                  />
                  <button
                    type="button"
                    className="tag-sub-btn"
                    onClick={handleNameFromTags}
                    title="Сформировать имя файла из тегов: Исполнитель - Название"
                  >
                    Из тегов
                  </button>
                </div>
              </div>

              {/* Folder Path Row — located under filename input without file name */}
              <div className="tag-field-row">
                <label className="tag-lbl">Папка:</label>
                <div className="tag-folderpath-bar" title={currentFilePath ? currentFilePath.replace(/[/\\][^/\\]*$/, "") : ""}>
                  <span className="tag-filepath-text">
                    {currentFilePath ? currentFilePath.replace(/[/\\][^/\\]*$/, "") : ""}
                  </span>
                </div>
              </div>
            </div>
          </div>
        ) : (
          <div className="tag-error-box">{errorMessage || "Ошибка загрузки"}</div>
        )}

        {/* Footer */}
        <div className="tag-modal-footer">
          <div className="tag-footer-left">
            <button
              className="tag-delete-btn"
              onClick={() => setShowDeleteConfirm(true)}
              disabled={saving}
              title="Переместить файл в корзину и удалить из библиотеки"
            >
              Удалить
            </button>
            <button
              className="tag-move-btn"
              onClick={handleOpenMoveFolderModal}
              disabled={saving}
              title="Переместить трек в другую папку библиотеки"
            >
              Переместить в папку...
            </button>
          </div>

          <div className="tag-footer-right">
            {tags && errorMessage && (
              <span className="tag-footer-err" title={errorMessage}>
                {errorMessage}
              </span>
            )}
            {successMessage && <span className="tag-footer-success">{successMessage}</span>}
            <button className="tag-cancel-btn" onClick={onClose} disabled={saving}>
              Отмена
            </button>
            <button className="tag-save-btn" onClick={handleSave} disabled={saving || !tags}>
              {saving ? "Сохранение..." : "Сохранить теги"}
            </button>
          </div>
        </div>

        {/* Delete Confirmation Dialog */}
        {showDeleteConfirm && (
          <div className="tag-confirm-dialog" onClick={(e) => e.stopPropagation()}>
            <h4 className="tag-confirm-title">Подтверждение удаления</h4>
            <p className="tag-confirm-msg">
              Вы уверены, что хотите удалить этот трек?
              <br />
              Файл будет перемещен в корзину системы и удален из библиотеки плеера.
            </p>
            <div className="tag-confirm-actions">
              <button className="tag-cancel-btn" onClick={() => setShowDeleteConfirm(false)}>
                Отмена
              </button>
              <button className="tag-delete-btn" onClick={handleConfirmDelete}>
                Удалить в корзину
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
