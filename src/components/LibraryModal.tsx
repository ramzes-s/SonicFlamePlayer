import React, { useState, useEffect, useMemo } from "react";
import {
  FlameIcon,
  WindowCloseIcon,
  HeartIcon,
  BarsIcon,
} from "../assets/icons";
import {
  LibraryTrackDto,
  LibraryArtistDto,
  invokeGetLibraryTracks,
  invokeGetLibraryArtists,
  invokeGetAllGenres,
  invokeToggleFavorite,
  invokeShowInFolder,
  invokeGetArtistCollagesBatch,
} from "../utils/audioBridge";
import { emit } from "@tauri-apps/api/event";
import "./LibraryModal.css";

interface LibraryModalProps {
  isOpen: boolean;
  onClose: () => void;
  onPlayTrack?: (track: LibraryTrackDto) => void;
  onPlayArtist?: (artistName: string) => void;
  onEditTags?: (filepath: string) => void;
}

type SortColumn =
  | "title"
  | "artist"
  | "album"
  | "genre"
  | "folder"
  | "duration"
  | "bitrate"
  | "play_count"
  | "is_favorite";

type SortDirection = "asc" | "desc";

// Global in-session cache for artist collages (disk cache lives in covers/artists on Rust side)
const globalArtistCollageCache = new Map<string, string | null>();

// Fast presentational Artist card with instant rendering
const ArtistCard: React.FC<{
  artist: LibraryArtistDto;
  cover?: string | null;
  onSelect: (name: string) => void;
}> = React.memo(({ artist, cover, onSelect }) => {
  const collageUrl = cover !== undefined ? cover : globalArtistCollageCache.get(artist.name) ?? null;

  return (
    <div
      className="library-artist-card"
      onClick={() => onSelect(artist.name)}
      title={`Воспроизвести все треки: ${artist.name}`}
    >
      <div className="artist-card-cover-container">
        {!collageUrl ? (
          <div className="artist-card-placeholder">
            <BarsIcon size={42} color="rgba(255, 255, 255, 0.25)" />
          </div>
        ) : (
          <div className="artist-collage-single">
            <img src={collageUrl} alt="" loading="lazy" />
          </div>
        )}
        <div className="artist-card-gradient" />
      </div>
      <div className="artist-card-info">
        <div className="artist-card-name" title={artist.name}>
          {artist.name}
        </div>
        <div className="artist-card-count">{artist.track_count} треков</div>
      </div>
    </div>
  );
});

export const LibraryModal: React.FC<LibraryModalProps> = ({
  isOpen,
  onClose,
  onPlayTrack,
  onPlayArtist,
  onEditTags,
}) => {
  const [activeTab, setActiveTab] = useState<"tracks" | "artists">("tracks");
  const [tracks, setTracks] = useState<LibraryTrackDto[]>([]);
  const [artists, setArtists] = useState<LibraryArtistDto[]>([]);
  const [genres, setGenres] = useState<string[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [artistCovers, setArtistCovers] = useState<Record<string, string | null>>({});
  const [isBuildingCollages, setIsBuildingCollages] = useState(false);

  // Filters
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedGenre, setSelectedGenre] = useState("");
  const [onlyFavorites, setOnlyFavorites] = useState(false);

  // Sorting
  const [sortCol, setSortCol] = useState<SortColumn>("title");
  const [sortDir, setSortDir] = useState<SortDirection>("asc");

  // Context Menu
  const [contextMenu, setContextMenu] = useState<{
    visible: boolean;
    x: number;
    y: number;
    track: LibraryTrackDto | null;
  }>({ visible: false, x: 0, y: 0, track: null });

  // Initial load
  useEffect(() => {
    if (isOpen) {
      loadData();
    }
  }, [isOpen]);

  const loadData = async () => {
    setIsLoading(true);
    try {
      const [trackList, artistList, genreList] = await Promise.all([
        invokeGetLibraryTracks(),
        invokeGetLibraryArtists(),
        invokeGetAllGenres(),
      ]);
      setTracks(trackList);
      setArtists(artistList);
      setGenres(genreList);
    } catch (err) {
      console.warn("Failed to load library data:", err);
    } finally {
      setIsLoading(false);
    }
  };

  // Close context menu on outside click or escape
  useEffect(() => {
    const handleWindowClick = () => {
      if (contextMenu.visible) {
        setContextMenu({ visible: false, x: 0, y: 0, track: null });
      }
    };
    window.addEventListener("click", handleWindowClick);
    return () => window.removeEventListener("click", handleWindowClick);
  }, [contextMenu.visible]);

  // Filtered and sorted tracks
  const filteredTracks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return tracks.filter((t) => {
      if (onlyFavorites && !t.is_favorite) return false;
      if (selectedGenre) {
        const trackGenres = t.genre.split(/[;:/,\0]+/).map((s) => s.trim().toLowerCase());
        if (!trackGenres.includes(selectedGenre.toLowerCase())) {
          return false;
        }
      }
      if (q) {
        const inTitle = t.title.toLowerCase().includes(q);
        const inArtist = t.artist.toLowerCase().includes(q);
        const inAlbum = t.album.toLowerCase().includes(q);
        const inGenre = t.genre.toLowerCase().includes(q);
        const inFolder = t.folder.toLowerCase().includes(q);
        if (!inTitle && !inArtist && !inAlbum && !inGenre && !inFolder) {
          return false;
        }
      }
      return true;
    });
  }, [tracks, searchQuery, selectedGenre, onlyFavorites]);

  const sortedTracks = useMemo(() => {
    const sorted = [...filteredTracks];
    sorted.sort((a, b) => {
      let vA: any = a[sortCol];
      let vB: any = b[sortCol];

      if (typeof vA === "string") {
        vA = vA.toLowerCase();
        vB = (vB || "").toLowerCase();
      }
      if (vA === undefined || vA === null) vA = "";
      if (vB === undefined || vB === null) vB = "";

      if (vA < vB) return sortDir === "asc" ? -1 : 1;
      if (vA > vB) return sortDir === "asc" ? 1 : -1;
      return 0;
    });
    return sorted;
  }, [filteredTracks, sortCol, sortDir]);

  // Filtered artists
  const filteredArtists = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return artists;
    return artists.filter((a) => a.name.toLowerCase().includes(q));
  }, [artists, searchQuery]);

  // Progressive batch collage loader backed by persistent Rust disk cache
  useEffect(() => {
    if (activeTab !== "artists" || filteredArtists.length === 0) {
      setIsBuildingCollages(false);
      return;
    }

    let isCancelled = false;
    const pendingArtists = filteredArtists.filter(
      (a) => !globalArtistCollageCache.has(a.name)
    );

    if (pendingArtists.length === 0) {
      setIsBuildingCollages(false);
      return;
    }

    setIsBuildingCollages(true);

    const processBatches = async () => {
      const BATCH_SIZE = 20;
      for (let i = 0; i < pendingArtists.length && !isCancelled; i += BATCH_SIZE) {
        const chunk = pendingArtists.slice(i, i + BATCH_SIZE);
        const results = await invokeGetArtistCollagesBatch(
          chunk.map((a) => ({
            name: a.name,
            sample_filepaths: a.sample_filepaths,
          }))
        );

        if (isCancelled) break;

        if (results.length > 0) {
          const batchPatch: Record<string, string | null> = {};
          for (const res of results) {
            globalArtistCollageCache.set(res.name, res.collage_data);
            batchPatch[res.name] = res.collage_data;
          }
          setArtistCovers((prev) => ({
            ...prev,
            ...batchPatch,
          }));
        }

        // Yield to UI thread so scrolling stays responsive while first-time collages build
        await new Promise((resolve) => setTimeout(resolve, 10));
      }

      if (!isCancelled) {
        setIsBuildingCollages(false);
      }
    };

    processBatches();

    return () => {
      isCancelled = true;
      setIsBuildingCollages(false);
    };
  }, [activeTab, filteredArtists]);

  const handleSort = (col: SortColumn) => {
    if (sortCol === col) {
      setSortDir((prev) => (prev === "asc" ? "desc" : "asc"));
    } else {
      setSortCol(col);
      setSortDir("asc");
    }
  };

  const handleResetFilters = () => {
    setSearchQuery("");
    setSelectedGenre("");
    setOnlyFavorites(false);
  };

  const handleToggleFavorite = async (e: React.MouseEvent, track: LibraryTrackDto) => {
    e.stopPropagation();
    try {
      const newStatus = await invokeToggleFavorite(track.filepath);
      setTracks((prev) =>
        prev.map((t) =>
          t.filepath === track.filepath ? { ...t, is_favorite: newStatus } : t
        )
      );
    } catch (err) {
      console.warn("Toggle favorite error:", err);
    }
  };

  const handleTrackDoubleClick = (track: LibraryTrackDto) => {
    if (onPlayTrack) {
      onPlayTrack(track);
    } else {
      emit("library-play-track", {
        filepath: track.filepath,
        title: track.title,
        artist: track.artist,
        album: track.album,
        duration: track.duration,
      });
    }
  };

  const handleArtistSelect = (artistName: string) => {
    if (onPlayArtist) {
      onPlayArtist(artistName);
    } else {
      emit("library-play-artist", { artist: artistName });
    }
  };

  const handleContextMenu = (e: React.MouseEvent, track: LibraryTrackDto) => {
    e.preventDefault();
    e.stopPropagation();
    const menuWidth = 210;
    const menuHeight = 160;
    const x = Math.min(e.clientX, window.innerWidth - menuWidth - 12);
    const y = Math.min(e.clientY, window.innerHeight - menuHeight - 12);
    setContextMenu({
      visible: true,
      x: Math.max(12, x),
      y: Math.max(12, y),
      track,
    });
  };

  const handlePlayFromMenu = () => {
    if (contextMenu.track) {
      handleTrackDoubleClick(contextMenu.track);
    }
    setContextMenu({ visible: false, x: 0, y: 0, track: null });
  };

  const handlePlayArtistFromMenu = () => {
    if (contextMenu.track) {
      handleArtistSelect(contextMenu.track.artist);
    }
    setContextMenu({ visible: false, x: 0, y: 0, track: null });
  };

  const handleEditTagsFromMenu = () => {
    if (contextMenu.track) {
      if (onEditTags) {
        onEditTags(contextMenu.track.filepath);
      } else {
        emit("library-edit-tags", { filepath: contextMenu.track.filepath });
      }
    }
    setContextMenu({ visible: false, x: 0, y: 0, track: null });
  };

  const handleShowInFolderFromMenu = async () => {
    if (contextMenu.track) {
      await invokeShowInFolder(contextMenu.track.filepath);
    }
    setContextMenu({ visible: false, x: 0, y: 0, track: null });
  };

  if (!isOpen) return null;

  return (
    <div className="library-window-container" onClick={() => contextMenu.visible && setContextMenu({ visible: false, x: 0, y: 0, track: null })}>
      {/* Title bar with integrated tab switcher */}
      <div className="library-title-bar" data-tauri-drag-region>
        <div className="library-title-left" data-tauri-drag-region>
          <FlameIcon size={18} color="var(--accent-color, #f97316)" />
          <span className="library-window-title">Библиотека</span>
        </div>

        <div className="library-tabs" data-tauri-drag-region="false">
          <button
            className={`library-tab-btn ${activeTab === "tracks" ? "active" : ""}`}
            onClick={() => setActiveTab("tracks")}
          >
            Треки
          </button>
          <button
            className={`library-tab-btn ${activeTab === "artists" ? "active" : ""}`}
            onClick={() => setActiveTab("artists")}
          >
            Исполнители
          </button>
        </div>

        <button className="library-close-btn" onClick={onClose} aria-label="Закрыть">
          <WindowCloseIcon size={14} />
        </button>
      </div>

      {/* Filter / Search Bar */}
      <div className="library-filter-bar">
        <div className="library-search-wrapper">
          <input
            type="text"
            className="library-search-input"
            placeholder="Поиск по всем полям..."
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
          />
        </div>

        {activeTab === "tracks" && (
          <div className="library-filter-controls">
            <select
              className="library-genre-select"
              value={selectedGenre}
              onChange={(e) => setSelectedGenre(e.target.value)}
            >
              <option value="">Все жанры</option>
              {genres.map((g) => (
                <option key={g} value={g}>
                  {g}
                </option>
              ))}
            </select>

            <button
              className={`library-fav-btn ${onlyFavorites ? "active" : ""}`}
              onClick={() => setOnlyFavorites((prev) => !prev)}
              title="Показать только избранные"
            >
              <HeartIcon size={14} filled={onlyFavorites} />
              <span>Избранные</span>
            </button>

            <button
              className="library-reset-btn"
              onClick={handleResetFilters}
              title="Сбросить фильтры"
            >
              ✕ Сброс
            </button>
          </div>
        )}
      </div>

      {/* Content Area */}
      <div className="library-content-body">
        {activeTab === "tracks" ? (
          <div className="library-table-container">
            <table className="library-table">
              <thead>
                <tr>
                  <th onClick={() => handleSort("title")} className="col-title">
                    Название {sortCol === "title" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("artist")} className="col-artist">
                    Артист {sortCol === "artist" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("album")} className="col-album">
                    Альбом {sortCol === "album" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("genre")} className="col-genre">
                    Жанр {sortCol === "genre" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("folder")} className="col-folder">
                    Папка {sortCol === "folder" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("duration")} className="col-duration">
                    Длительность {sortCol === "duration" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("bitrate")} className="col-bitrate">
                    Битрейт {sortCol === "bitrate" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("play_count")} className="col-playcount">
                    Топ {sortCol === "play_count" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                  <th onClick={() => handleSort("is_favorite")} className="col-favorite">
                    ★ {sortCol === "is_favorite" && (sortDir === "asc" ? "▲" : "▼")}
                  </th>
                </tr>
              </thead>
              <tbody>
                {isLoading ? (
                  <tr>
                    <td colSpan={9} className="library-empty-cell">
                      Загрузка фонотеки...
                    </td>
                  </tr>
                ) : sortedTracks.length === 0 ? (
                  <tr>
                    <td colSpan={9} className="library-empty-cell">
                      Треки не найдены
                    </td>
                  </tr>
                ) : (
                  sortedTracks.map((track) => (
                    <tr
                      key={track.filepath}
                      onDoubleClick={() => handleTrackDoubleClick(track)}
                      onContextMenu={(e) => handleContextMenu(e, track)}
                      className="library-track-row"
                    >
                      <td className="col-title" title={track.title}>
                        {track.title || "—"}
                      </td>
                      <td className="col-artist" title={track.artist}>
                        {track.artist || "—"}
                      </td>
                      <td className="col-album" title={track.album}>
                        {track.album || "—"}
                      </td>
                      <td className="col-genre" title={track.genre}>
                        {track.genre || "—"}
                      </td>
                      <td className="col-folder" title={track.folder}>
                        {track.folder || "—"}
                      </td>
                      <td className="col-duration">{track.formatted_duration}</td>
                      <td className="col-bitrate">
                        {track.bitrate ? `${track.bitrate} kbps` : "—"}
                      </td>
                      <td className="col-playcount">{track.play_count}</td>
                      <td
                        className="col-favorite"
                        onClick={(e) => handleToggleFavorite(e, track)}
                        title={track.is_favorite ? "Удалить из избранного" : "Добавить в избранное"}
                      >
                        <span className={`library-star-icon ${track.is_favorite ? "filled" : ""}`}>
                          ★
                        </span>
                      </td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="library-artists-grid-container">
            {isLoading ? (
              <div className="library-empty-artists">Загрузка исполнителей...</div>
            ) : filteredArtists.length === 0 ? (
              <div className="library-empty-artists">Исполнители не найдены</div>
            ) : (
              <div className="library-artists-grid">
                {filteredArtists.map((artist) => (
                  <ArtistCard
                    key={artist.name}
                    artist={artist}
                    cover={artistCovers[artist.name]}
                    onSelect={handleArtistSelect}
                  />
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      {/* Footer Status Bar */}
      <div className="library-status-bar">
        <span>
          {activeTab === "tracks"
            ? `Найдено: ${sortedTracks.length} треков`
            : `Исполнителей: ${filteredArtists.length}${isBuildingCollages ? " (загрузка обложек...)" : ""}`}
        </span>
      </div>

      {/* Running Bottom Progress Bar for Background Tasks */}
      {(isLoading || isBuildingCollages) && (
        <div className="library-running-bar" title="Выполняется фоновая загрузка..." />
      )}

      {/* Context Menu */}
      {contextMenu.visible && contextMenu.track && (
        <div
          className="library-context-menu"
          style={{ top: contextMenu.y, left: contextMenu.x }}
          onClick={(e) => e.stopPropagation()}
        >
          <div className="context-menu-item" onClick={handlePlayFromMenu}>
            Воспроизвести
          </div>
          <div className="context-menu-item" onClick={handlePlayArtistFromMenu}>
            Все треки артиста
          </div>
          <div className="context-menu-divider" />
          <div className="context-menu-item" onClick={handleEditTagsFromMenu}>
            Редактировать теги
          </div>
          <div className="context-menu-item" onClick={handleShowInFolderFromMenu}>
            Открыть в проводнике
          </div>
        </div>
      )}
    </div>
  );
};

export default LibraryModal;
