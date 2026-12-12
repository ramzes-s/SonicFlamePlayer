import React, { useRef, useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { useVirtualizer } from "@tanstack/react-virtual";
import { Track } from "../types";
import { CrownIcon, HeartIcon } from "../assets/icons";
import { invokeShowInFolder, invokeDeleteFileToTrash } from "../utils/audioBridge";
import "./Playlist.css";

interface PlaylistProps {
  tracks: Track[];
  currentTrackId?: string;
  onSelectTrack: (track: Track) => void;
  onToggleFavorite: (trackId: string, e: React.MouseEvent) => void;
  onTrackDeleted?: (trackId: string) => void;
  onOpenTagEditor?: (filePath: string) => void;
  onAddToPlaylist?: (filePath: string) => void;
  canRemoveFromPlaylist?: boolean;
  onRemoveFromPlaylist?: (track: Track) => void;
  onShowArtistTracks?: (artist: string) => void;
  playlistDisplayMode?: "artist_top" | "title_top";
  showBitrateBadge?: boolean;
  scrollToActiveSignal?: number;
}

const ROW_HEIGHT_DEFAULT = 48;
const ROW_HEIGHT_OLED = 50;

const getThemeRowHeight = () =>
  typeof document !== "undefined" &&
  document.documentElement.getAttribute("data-theme") === "oled-black"
    ? ROW_HEIGHT_OLED
    : ROW_HEIGHT_DEFAULT;

function renderTrackTitle(title: string): React.ReactNode {
  if (!title || !title.includes("(")) return title;
  const parts = title.split(/(\([^)]*\))/g);
  if (parts.length <= 1) return title;
  return parts.map((part, idx) =>
    part.startsWith("(") && part.endsWith(")") ? (
      <span key={idx} className="track-title-paren">
        {part}
      </span>
    ) : (
      <React.Fragment key={idx}>{part}</React.Fragment>
    )
  );
}

export const Playlist: React.FC<PlaylistProps> = ({
  tracks,
  currentTrackId,
  onSelectTrack,
  onToggleFavorite,
  onTrackDeleted,
  onOpenTagEditor,
  onAddToPlaylist,
  canRemoveFromPlaylist = false,
  onRemoveFromPlaylist,
  onShowArtistTracks,
  playlistDisplayMode = "artist_top",
  showBitrateBadge = true,
  scrollToActiveSignal = 0,
}) => {
  const parentRef = useRef<HTMLDivElement>(null);
  const scrolledForTrackRef = useRef<string | undefined>(undefined);
  const lastScrollSignalRef = useRef<number>(scrollToActiveSignal);
  const [contextMenu, setContextMenu] = useState<{
    visible: boolean;
    x: number;
    y: number;
    track: Track | null;
  }>({ visible: false, x: 0, y: 0, track: null });

  const [rowHeight, setRowHeight] = useState<number>(getThemeRowHeight);
  const virtualizer = useVirtualizer({
    count: tracks.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => rowHeight,
    overscan: 6,
  });

  useEffect(() => {
    const updateHeight = () => {
      setRowHeight(getThemeRowHeight());
    };
    const observer = new MutationObserver(updateHeight);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    virtualizer.measure();
  }, [rowHeight, virtualizer]);

  // Auto-scroll to active track ONLY when track changes (or once when tracks first populate for it)
  // or when explicitly requested (e.g. clicking on the current track cover art).
  useEffect(() => {
    if (!currentTrackId) {
      scrolledForTrackRef.current = undefined;
      return;
    }

    const signalChanged = scrollToActiveSignal !== lastScrollSignalRef.current;
    if (signalChanged) {
      lastScrollSignalRef.current = scrollToActiveSignal;
    }

    const trackChanged = scrolledForTrackRef.current !== currentTrackId;
    if (!signalChanged && !trackChanged) {
      return;
    }

    const activeIndex = tracks.findIndex(
      (t) => t.id === currentTrackId || t.filePath === currentTrackId
    );
    if (activeIndex >= 0) {
      scrolledForTrackRef.current = currentTrackId;
      const scrollEl = parentRef.current;
      if (scrollEl && scrollEl.clientHeight > 0) {
        const viewH = scrollEl.clientHeight;
        const visibleRows = Math.max(1, Math.floor(viewH / rowHeight));
        const maxScroll = Math.max(0, tracks.length * rowHeight - viewH);
        if (signalChanged) {
          const targetRow = Math.max(0, activeIndex - Math.floor((visibleRows - 1) / 2));
          scrollEl.scrollTo({
            top: Math.min(maxScroll, targetRow * rowHeight),
            behavior: "smooth",
          });
        } else {
          const itemTop = activeIndex * rowHeight;
          const itemBottom = itemTop + rowHeight;
          const curTop = scrollEl.scrollTop;
          if (itemTop < curTop) {
            scrollEl.scrollTo({ top: itemTop, behavior: "smooth" });
          } else if (itemBottom > curTop + viewH) {
            const targetRow = Math.max(0, activeIndex - visibleRows + 1);
            scrollEl.scrollTo({
              top: Math.min(maxScroll, targetRow * rowHeight),
              behavior: "smooth",
            });
          }
        }
      } else {
        virtualizer.scrollToIndex(activeIndex, {
          align: signalChanged ? "center" : "auto",
          behavior: "smooth",
        });
      }
    }
  }, [currentTrackId, scrollToActiveSignal, tracks.length]);

  // Close context menu on global click
  useEffect(() => {
    const handleGlobalClick = () => {
      if (contextMenu.visible) {
        setContextMenu({ visible: false, x: 0, y: 0, track: null });
      }
    };
    window.addEventListener("click", handleGlobalClick);
    return () => window.removeEventListener("click", handleGlobalClick);
  }, [contextMenu.visible]);

  const handleContextMenu = (e: React.MouseEvent, track: Track) => {
    e.preventDefault();
    e.stopPropagation();
    const menuWidth = 220;
    const menuHeight = canRemoveFromPlaylist ? 205 : 165;
    const x = Math.min(e.clientX, window.innerWidth - menuWidth - 12);
    const y = Math.min(e.clientY, window.innerHeight - menuHeight - 12);
    setContextMenu({
      visible: true,
      x: Math.max(12, x),
      y: Math.max(12, y),
      track,
    });
  };

  const handleShowInExplorer = () => {
    if (contextMenu.track?.filePath) {
      invokeShowInFolder(contextMenu.track.filePath);
    }
    setContextMenu({ visible: false, x: 0, y: 0, track: null });
  };

  const handleDeleteToTrash = async () => {
    if (!contextMenu.track) return;
    const target = contextMenu.track;
    if (window.confirm(`Удалить файл "${target.title}" в Корзину Windows?`)) {
      if (target.filePath) {
        await invokeDeleteFileToTrash(target.filePath);
      }
      if (onTrackDeleted) {
        onTrackDeleted(target.id);
      }
    }
    setContextMenu({ visible: false, x: 0, y: 0, track: null });
  };

  return (
    <div className="playlist-container">
      <div
        ref={parentRef}
        className="playlist-scroll-area"
        style={{ overflowY: contextMenu.visible ? "hidden" : "auto" }}
      >
        <div
          style={{
            height: `${virtualizer.getTotalSize()}px`,
            width: "100%",
            position: "relative",
          }}
        >
          {virtualizer.getVirtualItems().map((virtualRow) => {
            const track = tracks[virtualRow.index];
            if (!track) return null;
            const isActive =
              Boolean(currentTrackId) &&
              (track.id === currentTrackId || track.filePath === currentTrackId);

            return (
              <div
                key={track.id || virtualRow.index}
                className={`playlist-row ${isActive ? "active" : ""}`}
                style={{
                  position: "absolute",
                  top: 0,
                  left: 0,
                  width: "100%",
                  height: `${virtualRow.size}px`,
                  transform: `translateY(${virtualRow.start}px)`,
                }}
                onClick={() => onSelectTrack(track)}
                onContextMenu={(e) => handleContextMenu(e, track)}
              >
                {/* Left Column: Title and Artist according to display mode */}
                <div className="track-info-col">
                  {playlistDisplayMode === "artist_top" ? (
                    <>
                      <div className={`track-row-title ${isActive ? "active" : ""}`}>
                        {track.artist}
                      </div>
                      <div className="track-row-artist">{renderTrackTitle(track.title)}</div>
                    </>
                  ) : (
                    <>
                      <div className={`track-row-title ${isActive ? "active" : ""}`}>
                        {renderTrackTitle(track.title)}
                      </div>
                      <div className="track-row-artist">{track.artist}</div>
                    </>
                  )}
                </div>

                {/* Right Column: Badges, Duration, Heart */}
                <div className="track-meta-col">
                  {/* Lossless Crown Icon (FLAC) */}
                  {track.isLossless && (
                    <span className="badge-crown" title="Lossless Audio (FLAC)">
                      <CrownIcon size={15} color="#cccccc" />
                    </span>
                  )}

                  {/* Bitrate Badge (kbps) */}
                  {showBitrateBadge && Boolean(track.bitrate) && (
                    <span className="bitrate-pill" title={`${track.bitrate} kbps`}>
                      {track.bitrate} kb
                    </span>
                  )}

                  {/* Genre Pills */}
                  {track.genres.map((genre, idx) => (
                    <span key={idx} className="genre-pill">
                      {genre}
                    </span>
                  ))}

                  {/* Duration */}
                  <span className="track-duration">{track.formattedDuration}</span>

                  {/* Favorite Heart */}
                  <button
                    className={`heart-btn ${track.isFavorite ? "active" : ""}`}
                    onClick={(e) => onToggleFavorite(track.id, e)}
                    title={track.isFavorite ? "В избранном" : "Добавить в избранное"}
                    aria-label="Избранное"
                  >
                    <HeartIcon
                      size={16}
                      color={
                        track.isFavorite
                          ? isActive
                            ? "var(--accent-color, #fbbf24)"
                            : "var(--sf-text-secondary)"
                          : "var(--sf-text-dim)"
                      }
                      filled={track.isFavorite}
                    />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>

      {/* Context Menu with Background Blocker (Portaled to body to avoid backdrop-filter fixed positioning offset) */}
      {contextMenu.visible && createPortal(
        <>
          <div
            className="context-menu-backdrop"
            onClick={(e) => {
              e.preventDefault();
              e.stopPropagation();
              setContextMenu({ visible: false, x: 0, y: 0, track: null });
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              e.stopPropagation();
              setContextMenu({ visible: false, x: 0, y: 0, track: null });
            }}
            onWheel={(e) => {
              e.preventDefault();
              e.stopPropagation();
            }}
          />
          <div
            className="playlist-context-menu"
            style={{ top: contextMenu.y, left: contextMenu.x }}
            onClick={(e) => e.stopPropagation()}
          >
            <button
              className="context-menu-item"
              onClick={() => {
                if (contextMenu.track?.artist && onShowArtistTracks) {
                  onShowArtistTracks(contextMenu.track.artist);
                }
                setContextMenu({ visible: false, x: 0, y: 0, track: null });
              }}
            >
              Все треки исполнителя
            </button>
            <div className="context-menu-divider" />
            <button
              className="context-menu-item"
              onClick={() => {
                if (contextMenu.track?.filePath && onAddToPlaylist) {
                  onAddToPlaylist(contextMenu.track.filePath);
                }
                setContextMenu({ visible: false, x: 0, y: 0, track: null });
              }}
            >
              Добавить в плейлист...
            </button>
            {canRemoveFromPlaylist && onRemoveFromPlaylist && (
              <button
                className="context-menu-item danger"
                onClick={() => {
                  if (contextMenu.track) {
                    onRemoveFromPlaylist(contextMenu.track);
                  }
                  setContextMenu({ visible: false, x: 0, y: 0, track: null });
                }}
              >
                Удалить из плейлиста
              </button>
            )}
            <div className="context-menu-divider" />
            <button className="context-menu-item" onClick={handleShowInExplorer}>
              Показать в Проводнике
            </button>
            <button
              className="context-menu-item"
              onClick={() => {
                if (contextMenu.track?.filePath && onOpenTagEditor) {
                  onOpenTagEditor(contextMenu.track.filePath);
                }
                setContextMenu({ visible: false, x: 0, y: 0, track: null });
              }}
            >
              Редактор тегов
            </button>
            <div className="context-menu-divider" />
            <button className="context-menu-item danger" onClick={handleDeleteToTrash}>
              Удалить в Корзину Windows
            </button>
          </div>
        </>,
        document.body
      )}
    </div>
  );
};
