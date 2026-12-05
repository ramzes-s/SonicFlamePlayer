import React, { useState, useEffect, useCallback } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { WindowCloseIcon, PlaylistIcon, HeartIcon, StarIcon, ClockIcon } from "../assets/icons";
import { Track } from "../types";
import { formatTime } from "../utils/formatters";
import {
  invokeGetCustomPlaylists,
  invokeCreateCustomPlaylist,
  invokeDeleteCustomPlaylist,
  invokeRenameCustomPlaylist,
  invokeAddTrackToCustomPlaylist,
  invokeRemoveTrackFromCustomPlaylist,
  invokeGetPlaylistTracks,
  invokeToggleFavorite,
  PlaylistHeaderDto,
} from "../utils/audioBridge";
import "./PlaylistsModal.css";

interface PlaylistsModalProps {
  isOpen: boolean;
  activePlaylistId?: string | null;
  trackToAddToPlaylist?: string | null;
  onClose: () => void;
  onSelectPlaylist: (kind: string, name: string) => void;
}

export const PlaylistsModal: React.FC<PlaylistsModalProps> = ({
  isOpen,
  activePlaylistId,
  trackToAddToPlaylist,
  onClose,
  onSelectPlaylist,
}) => {
  const [customPlaylists, setCustomPlaylists] = useState<PlaylistHeaderDto[]>([]);
  const [newPlaylistName, setNewPlaylistName] = useState<string>("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState<string>("");
  const [isLoading, setIsLoading] = useState<boolean>(false);
  const [notification, setNotification] = useState<string>("");
  const [selectedPlaylistId, setSelectedPlaylistId] = useState<string | null>(null);
  const [selectedTracks, setSelectedTracks] = useState<Track[]>([]);
  const [isLoadingTracks, setIsLoadingTracks] = useState<boolean>(false);

  const loadSelectedTracks = useCallback(async (playlistId: string) => {
    setIsLoadingTracks(true);
    try {
      const list = await invokeGetPlaylistTracks(`custom:${playlistId}`);
      setSelectedTracks(list);
    } catch (err) {
      console.error("Load custom playlist tracks error:", err);
      setSelectedTracks([]);
    } finally {
      setIsLoadingTracks(false);
    }
  }, []);

  const loadPlaylists = useCallback(async () => {
    setIsLoading(true);
    const list = await invokeGetCustomPlaylists();
    setCustomPlaylists(list);
    setIsLoading(false);
    return list;
  }, []);

  useEffect(() => {
    if (isOpen) {
      setNotification("");
      setEditingId(null);
      setNewPlaylistName("");
      loadPlaylists().then((list) => {
        if (!trackToAddToPlaylist && activePlaylistId?.startsWith("custom:")) {
          const activeId = activePlaylistId.slice("custom:".length);
          if (list.some((p) => p.id === activeId)) {
            setSelectedPlaylistId(activeId);
            loadSelectedTracks(activeId);
            return;
          }
        }
        setSelectedPlaylistId((prev) => {
          if (prev && list.some((p) => p.id === prev)) {
            loadSelectedTracks(prev);
            return prev;
          }
          setSelectedTracks([]);
          return null;
        });
      });
    }
  }, [isOpen, trackToAddToPlaylist, activePlaylistId, loadPlaylists, loadSelectedTracks]);

  useEffect(() => {
    if (!isOpen) return;
    let unlisten: (() => void) | undefined;
    listen<{ playlistId?: string }>("playlist-tracks-changed", async (e) => {
      await loadPlaylists();
      if (selectedPlaylistId && e.payload?.playlistId === selectedPlaylistId) {
        await loadSelectedTracks(selectedPlaylistId);
      }
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      if (unlisten) unlisten();
    };
  }, [isOpen, selectedPlaylistId, loadPlaylists, loadSelectedTracks]);

  if (!isOpen) return null;

  const trackFileName = trackToAddToPlaylist ? trackToAddToPlaylist.split(/[/\\]/).pop() || trackToAddToPlaylist : "";

  const handleAddTrackTo = async (pl: PlaylistHeaderDto) => {
    if (!trackToAddToPlaylist) return;
    try {
      await invokeAddTrackToCustomPlaylist(pl.id, trackToAddToPlaylist);
      await loadPlaylists();
      try {
        await emit("playlist-tracks-changed", { playlistId: pl.id });
      } catch {}
      setNotification(`Трек добавлен в «${pl.name}»!`);
      setTimeout(() => {
        onClose();
      }, 700);
    } catch (err) {
      console.error("Add track to playlist error:", err);
      setNotification("Ошибка добавления трека в плейлист");
    }
  };

  const handleCreate = async () => {
    const trimmed = newPlaylistName.trim();
    if (!trimmed) return;
    try {
      const created = await invokeCreateCustomPlaylist(trimmed);
      setNewPlaylistName("");
      if (trackToAddToPlaylist) {
        await invokeAddTrackToCustomPlaylist(created.id, trackToAddToPlaylist);
        setCustomPlaylists((prev) => [...prev, { ...created, track_count: 1 }]);
        try {
          await emit("playlist-tracks-changed", { playlistId: created.id });
        } catch {}
        setNotification(`Плейлист «${created.name}» создан и трек добавлен!`);
        setTimeout(() => {
          onClose();
        }, 700);
      } else {
        setCustomPlaylists((prev) => [...prev, created]);
      }
    } catch (err) {
      console.error("Create playlist error:", err);
      setNotification("Ошибка создания плейлиста");
    }
  };

  const handleAddFavoriteTrack = async () => {
    if (!trackToAddToPlaylist) {
      onSelectPlaylist("favorites", "Избранное");
      onClose();
      return;
    }
    try {
      const toggled = await invokeToggleFavorite(trackToAddToPlaylist);
      let msg = "Трек добавлен в Избранное!";
      if (!toggled) {
        await invokeToggleFavorite(trackToAddToPlaylist);
        msg = "Трек уже в Избранном!";
      }
      try {
        await emit("favorite-updated", { filePath: trackToAddToPlaylist, isFavorite: true });
      } catch {}
      setNotification(msg);
      setTimeout(() => {
        onClose();
      }, 700);
    } catch (err) {
      console.error("Add to favorites error:", err);
      setNotification("Ошибка добавления в Избранное");
    }
  };

  const handleDelete = async (id: string, name: string, e: React.MouseEvent) => {
    e.stopPropagation();
    if (!window.confirm(`Удалить плейлист "${name}"?`)) return;
    try {
      await invokeDeleteCustomPlaylist(id);
      setCustomPlaylists((prev) => prev.filter((p) => p.id !== id));
      if (selectedPlaylistId === id) {
        setSelectedPlaylistId(null);
        setSelectedTracks([]);
      }
      try {
        await emit("playlist-deleted", { id });
      } catch {}
    } catch (err) {
      console.error("Delete playlist error:", err);
    }
  };

  const handleRename = async (id: string) => {
    const trimmed = editName.trim();
    if (!trimmed) {
      setEditingId(null);
      return;
    }
    try {
      await invokeRenameCustomPlaylist(id, trimmed);
      setCustomPlaylists((prev) =>
        prev.map((p) => (p.id === id ? { ...p, name: trimmed } : p))
      );
      setEditingId(null);
      try {
        await emit("playlist-renamed", { id, name: trimmed });
      } catch {}
    } catch (err) {
      console.error("Rename playlist error:", err);
    }
  };

  const handleItemClick = (pl: PlaylistHeaderDto) => {
    if (trackToAddToPlaylist) {
      handleAddTrackTo(pl);
    } else {
      setSelectedPlaylistId(pl.id);
      loadSelectedTracks(pl.id);
    }
  };

  const handleLoadPlaylistToPlayer = (pl: PlaylistHeaderDto, e: React.MouseEvent) => {
    e.stopPropagation();
    onSelectPlaylist(`custom:${pl.id}`, pl.name);
    onClose();
  };

  const handleRemoveTrackFromPreview = async (track: Track, e: React.MouseEvent) => {
    e.stopPropagation();
    if (!selectedPlaylistId || !track.filePath) return;
    try {
      await invokeRemoveTrackFromCustomPlaylist(selectedPlaylistId, track.filePath);
      setSelectedTracks((prev) => prev.filter((t) => t.filePath !== track.filePath));
      setCustomPlaylists((prev) =>
        prev.map((p) =>
          p.id === selectedPlaylistId ? { ...p, track_count: Math.max(0, p.track_count - 1) } : p
        )
      );
      try {
        await emit("playlist-tracks-changed", { playlistId: selectedPlaylistId });
      } catch {}
    } catch (err) {
      console.error("Remove track from playlist preview error:", err);
    }
  };

  const selectedPlaylist = customPlaylists.find((p) => p.id === selectedPlaylistId) || null;

  return (
    <div className="playlists-modal-overlay" onClick={onClose}>
      <div className="playlists-modal-window" onClick={(e) => e.stopPropagation()}>
        {/* Header */}
        <div className="playlists-modal-header" data-tauri-drag-region>
          <div className="playlists-header-title" data-tauri-drag-region>
            <PlaylistIcon size={20} color="var(--accent-color, #fbbf24)" />
            <span>{trackToAddToPlaylist ? "Добавить трек в плейлист" : "Плейлисты"}</span>
          </div>
          <button className="playlists-close-btn" onClick={onClose} aria-label="Закрыть">
            <WindowCloseIcon size={14} />
          </button>
        </div>

        {trackToAddToPlaylist && (
          <div className="track-add-info-bar">
            <span className="track-add-lbl">Трек:</span>
            <span className="track-add-name">{trackFileName}</span>
          </div>
        )}

        {notification && (
          <div className="playlist-notification-toast">
            {notification}
          </div>
        )}

        {/* Content */}
        <div className="playlists-modal-content">
          {/* Smart Playlists Section */}
          <div className="playlists-section-label">СИСТЕМНЫЕ КОЛЛЕКЦИИ</div>
          <div className="smart-playlists-grid">
            <button
              className={`smart-playlist-card ${trackToAddToPlaylist ? "disabled" : ""}`}
              disabled={!!trackToAddToPlaylist}
              onClick={() => {
                if (!trackToAddToPlaylist) {
                  onSelectPlaylist("recently_added", "Недавно добавленные");
                  onClose();
                }
              }}
            >
              <div className="smart-icon-box clock">
                <ClockIcon size={22} color="#38bdf8" />
              </div>
              <div className="smart-playlist-info">
                <div className="smart-title">Недавно добавленные</div>
                <div className="smart-desc">
                  {trackToAddToPlaylist ? "Автоматическая коллекция" : "Свежие треки вашей библиотеки"}
                </div>
              </div>
            </button>

            <button
              className="smart-playlist-card"
              onClick={handleAddFavoriteTrack}
            >
              <div className="smart-icon-box heart">
                <HeartIcon size={22} color="#f43f5e" filled={true} />
              </div>
              <div className="smart-playlist-info">
                <div className="smart-title">Избранное</div>
                <div className="smart-desc">{trackToAddToPlaylist ? "Нажмите чтобы добавить трек" : "Все треки со значком сердца"}</div>
              </div>
            </button>

            <button
              className={`smart-playlist-card ${trackToAddToPlaylist ? "disabled" : ""}`}
              disabled={!!trackToAddToPlaylist}
              onClick={() => {
                if (!trackToAddToPlaylist) {
                  onSelectPlaylist("top", "Топ треков");
                  onClose();
                }
              }}
            >
              <div className="smart-icon-box star">
                <StarIcon size={22} color="#fbbf24" filled={true} />
              </div>
              <div className="smart-playlist-info">
                <div className="smart-title">Топ треков</div>
                <div className="smart-desc">
                  {trackToAddToPlaylist ? "Автоматическая коллекция" : "Наиболее часто воспроизводимые"}
                </div>
              </div>
            </button>
          </div>

          <div className="playlists-divider" />

          {/* Custom Playlists Section */}
          <div className="playlists-custom-header">
            <div className="playlists-section-label">ПОЛЬЗОВАТЕЛЬСКИЕ ПЛЕЙЛИСТЫ</div>
            <div className="create-playlist-row">
              <input
                type="text"
                placeholder={trackToAddToPlaylist ? "Создать и добавить..." : "Новый плейлист..."}
                value={newPlaylistName}
                onChange={(e) => setNewPlaylistName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") handleCreate();
                }}
              />
              <button
                className="create-btn"
                onClick={handleCreate}
                disabled={!newPlaylistName.trim()}
              >
                {trackToAddToPlaylist ? "Создать и добавить" : "Создать"}
              </button>
            </div>
          </div>

          <div className="custom-playlists-list">
            {isLoading && <div className="playlists-empty">Загрузка...</div>}
            {!isLoading && customPlaylists.length === 0 && (
              <div className="playlists-empty">
                Нет созданных плейлистов. Введите имя выше и нажмите «{trackToAddToPlaylist ? "Создать и добавить" : "Создать"}».
              </div>
            )}
            {!isLoading &&
              customPlaylists.map((pl) => (
                <div
                  key={pl.id}
                  className={`custom-playlist-item ${
                    selectedPlaylistId === pl.id ? "selected" : ""
                  } ${activePlaylistId === `custom:${pl.id}` ? "active" : ""}`}
                  onClick={() => handleItemClick(pl)}
                >
                  <div className="custom-item-icon">
                    <PlaylistIcon size={18} />
                  </div>

                  <div className="custom-item-name">
                    {editingId === pl.id ? (
                      <input
                        type="text"
                        value={editName}
                        autoFocus
                        onClick={(e) => e.stopPropagation()}
                        onChange={(e) => setEditName(e.target.value)}
                        onBlur={() => handleRename(pl.id)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") handleRename(pl.id);
                          if (e.key === "Escape") setEditingId(null);
                        }}
                      />
                    ) : (
                      <span
                        onDoubleClick={(e) => {
                          e.stopPropagation();
                          setEditingId(pl.id);
                          setEditName(pl.name);
                        }}
                        title="Двойной клик для переименования"
                      >
                        {pl.name}
                      </span>
                    )}
                  </div>

                  <div className="custom-item-count">
                    {pl.track_count} {pl.track_count === 1 ? "трек" : "треков"}
                  </div>

                  {trackToAddToPlaylist ? (
                    <button
                      className="add-to-this-btn"
                      onClick={(e) => {
                        e.stopPropagation();
                        handleAddTrackTo(pl);
                      }}
                      title={`Добавить трек в «${pl.name}»`}
                    >
                      + Добавить
                    </button>
                  ) : (
                    <div className="custom-item-actions" onClick={(e) => e.stopPropagation()}>
                      <button
                        className="load-playlist-btn"
                        title="Загрузить плейлист в плеер"
                        onClick={(e) => handleLoadPlaylistToPlayer(pl, e)}
                      >
                        <svg width="11" height="11" viewBox="0 0 24 24" fill="currentColor">
                          <polygon points="5 3 19 12 5 21 5 3" />
                        </svg>
                        <span>Слушать</span>
                      </button>
                      <button
                        className="rename-playlist-btn"
                        title="Переименовать плейлист"
                        onClick={() => {
                          setEditingId(pl.id);
                          setEditName(pl.name);
                        }}
                      >
                        ✎
                      </button>
                      <button
                        className="delete-playlist-btn"
                        title="Удалить плейлист"
                        onClick={(e) => handleDelete(pl.id, pl.name, e)}
                      >
                        ×
                      </button>
                    </div>
                  )}
                </div>
              ))}
          </div>

          {/* Selected Custom Playlist Tracks Viewer */}
          {!trackToAddToPlaylist && (
            <div className="playlist-tracks-preview">
              <div className="playlist-preview-header">
                <div className="playlists-section-label">
                  {selectedPlaylist
                    ? `ТРЕКИ ПЛЕЙЛИСТА «${selectedPlaylist.name}» (${selectedTracks.length})`
                    : "ПРОСМОТР ТРЕКОВ ПЛЕЙЛИСТА"}
                </div>
                {selectedPlaylist && (
                  <button
                    className="load-playlist-btn"
                    title="Загрузить плейлист в плеер"
                    onClick={(e) => handleLoadPlaylistToPlayer(selectedPlaylist, e)}
                  >
                    <svg width="11" height="11" viewBox="0 0 24 24" fill="currentColor">
                      <polygon points="5 3 19 12 5 21 5 3" />
                    </svg>
                    <span>Слушать</span>
                  </button>
                )}
              </div>

              <div className="playlist-preview-tracks-list">
                {!selectedPlaylist ? (
                  <div className="playlists-empty">
                    Нажмите на пользовательский плейлист выше, чтобы посмотреть список треков.
                  </div>
                ) : isLoadingTracks ? (
                  <div className="playlists-empty">Загрузка треков...</div>
                ) : selectedTracks.length === 0 ? (
                  <div className="playlists-empty">
                    В плейлисте «{selectedPlaylist.name}» пока нет треков.
                  </div>
                ) : (
                  selectedTracks.map((tr, idx) => (
                    <div key={tr.filePath || tr.id || idx} className="playlist-preview-track-row">
                      <span className="preview-track-index">{idx + 1}</span>
                      <div className="preview-track-meta">
                        <span className="preview-track-title" title={tr.title}>
                          {tr.title || tr.filePath?.split(/[/\\]/).pop() || "Без названия"}
                        </span>
                        <span className="preview-track-artist" title={tr.artist}>
                          {tr.artist || "Неизвестный исполнитель"}
                        </span>
                      </div>
                      <span className="preview-track-duration">{formatTime(tr.duration || 0)}</span>
                      <button
                        className="preview-track-remove-btn"
                        title="Убрать трек из плейлиста"
                        onClick={(e) => handleRemoveTrackFromPreview(tr, e)}
                      >
                        ×
                      </button>
                    </div>
                  ))
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
