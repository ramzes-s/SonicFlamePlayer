import React, { useState, useEffect, useCallback, useRef } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  invokeGetAllSettings,
  invokeGetCurrentPlayingTrackInfo,
  invokeGetPlaybackStatus,
  invokeRestoreFromMiniWidget,
} from "../utils/audioBridge";
import "./MiniPlayerWidget.css";

function applyAccent(hex: string) {
  if (!hex) return;
  document.documentElement.style.setProperty("--accent-color", hex);
}

export const MiniPlayerWidget: React.FC = () => {
  const [artist, setArtist] = useState<string>("Unknown Artist");
  const [title, setTitle] = useState<string>("No Track");
  const [isPlaying, setIsPlaying] = useState<boolean>(false);
  const [opacity, setOpacity] = useState<number>(() => {
    const raw = (window as any).__MINI_WIDGET_OPACITY__;
    if (typeof raw === "number" && !isNaN(raw)) {
      return Math.max(0, Math.min(80, raw));
    }
    return 40;
  });
  const [isHovered, setIsHovered] = useState<boolean>(false);
  const pendingPlayStateRef = useRef<{ target: boolean; until: number } | null>(null);

  const applySyncedPlaying = useCallback((nextPlaying: boolean) => {
    const pending = pendingPlayStateRef.current;
    if (pending) {
      if (nextPlaying === pending.target) {
        pendingPlayStateRef.current = null;
      } else if (Date.now() < pending.until) {
        return;
      } else {
        pendingPlayStateRef.current = null;
      }
    }
    setIsPlaying(nextPlaying);
  }, []);

  const refreshFromBackend = useCallback(async () => {
    try {
      const [all, trackInfo, status] = await Promise.all([
        invokeGetAllSettings(),
        invokeGetCurrentPlayingTrackInfo(),
        invokeGetPlaybackStatus(),
      ]);

      if (all) {
        const acc = all.active_accent_color || all.accent_color;
        if (acc) applyAccent(acc);

        if (all.mini_widget_opacity !== undefined) {
          const parsed = parseInt(all.mini_widget_opacity, 10);
          if (!isNaN(parsed)) {
            setOpacity(Math.max(0, Math.min(80, parsed)));
          }
        }
      }

      if (trackInfo) {
        setArtist((trackInfo.artist || "Unknown Artist").trim().slice(0, 45));
        setTitle((trackInfo.title || "No Track").trim().slice(0, 45));
      }

      if (status) {
        applySyncedPlaying(status.state === "Playing");
      }
    } catch (err) {
      console.warn("MiniPlayerWidget refresh error:", err);
    }
  }, [applySyncedPlaying]);

  useEffect(() => {
    document.documentElement.classList.add("mini-widget-mode");
    document.body.classList.add("mini-widget-mode");
    refreshFromBackend();

    const unlisteners: Array<() => void> = [];
    const handleBlur = () => setIsHovered(false);
    window.addEventListener("blur", handleBlur);
    document.addEventListener("mouseleave", handleBlur);

    (async () => {
      unlisteners.push(
        await listen("mini-widget-refresh", () => {
          setIsHovered(false);
          pendingPlayStateRef.current = null;
          refreshFromBackend();
        })
      );

      unlisteners.push(
        await listen<{
          artist?: string;
          title?: string;
          isPlaying?: boolean;
          accentColor?: string;
        }>("mini-widget-sync", (e) => {
          const p = e.payload || {};
          if (p.artist !== undefined) setArtist((p.artist || "Unknown Artist").trim().slice(0, 45));
          if (p.title !== undefined) setTitle((p.title || "No Track").trim().slice(0, 45));
          if (p.isPlaying !== undefined) applySyncedPlaying(p.isPlaying);
          if (p.accentColor) applyAccent(p.accentColor);
        })
      );

      unlisteners.push(
        await listen<{ accentColor: string }>("accent-color-changed", (e) => {
          if (e.payload?.accentColor) applyAccent(e.payload.accentColor);
        })
      );

      unlisteners.push(
        await listen<{ key: string; value: string }>("settings-changed", (e) => {
          if (e.payload?.key === "mini_widget_opacity") {
            const parsed = parseInt(e.payload.value, 10);
            if (!isNaN(parsed)) {
              setOpacity(Math.max(0, Math.min(80, parsed)));
            }
          } else if (e.payload?.key === "accent_color" && e.payload.value) {
            applyAccent(e.payload.value);
          }
        })
      );
    })();

    // Keep state in sync if external controls (media keys / web remote) change playback
    const poll = setInterval(async () => {
      const status = await invokeGetPlaybackStatus();
      if (status) {
        applySyncedPlaying(status.state === "Playing");
      }
    }, 500);

    return () => {
      clearInterval(poll);
      window.removeEventListener("blur", handleBlur);
      document.removeEventListener("mouseleave", handleBlur);
      unlisteners.forEach((fn) => fn());
      document.documentElement.classList.remove("mini-widget-mode");
      document.body.classList.remove("mini-widget-mode");
    };
  }, [refreshFromBackend, applySyncedPlaying]);

  const handleExpand = async (e: React.MouseEvent) => {
    e.stopPropagation();
    setIsHovered(false);
    await invokeRestoreFromMiniWidget();
  };

  const handlePrev = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await emit("mini-widget-prev");
    } catch {}
  };

  const handlePlayPause = async (e: React.MouseEvent) => {
    e.stopPropagation();
    const nextPlaying = !isPlaying;
    pendingPlayStateRef.current = {
      target: nextPlaying,
      until: Date.now() + 1500,
    };
    setIsPlaying(nextPlaying);
    try {
      await emit("mini-widget-play-pause");
    } catch {}
  };

  const handleNext = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      await emit("mini-widget-next");
    } catch {}
  };

  const startDrag = async (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest("button")) return;
    try {
      await getCurrentWindow().startDragging();
    } catch {}
  };

  const idleAlpha = 1 - Math.max(0, Math.min(80, opacity)) / 100.0;
  const bgAlpha = isHovered ? 1 : idleAlpha;
  const transitionDuration = isHovered ? "200ms" : "300ms";

  return (
    <div
      className="mini-widget-root"
      onMouseEnter={() => setIsHovered(true)}
      onMouseLeave={() => setIsHovered(false)}
      onMouseDown={startDrag}
      style={{
        backgroundColor: `rgba(0, 0, 0, ${bgAlpha.toFixed(3)})`,
        transition: `background-color ${transitionDuration} ease`,
      }}
    >
      {/* Expand button (left) */}
      <button
        type="button"
        className="mini-icon-btn expand"
        onClick={handleExpand}
        aria-label="Развернуть плеер"
      >
        <svg width="24" height="24" viewBox="0 0 24 24" fill="currentColor">
          <path d="M7 14H5v5h5v-2H7v-3zm-2-4h2V7h3V5H5v5zm12 7h-3v2h5v-5h-2v3zM14 5v2h3v3h2V5h-5z" />
        </svg>
      </button>

      {/* Track info (center, draggable) */}
      <div className="mini-info-col" data-tauri-drag-region>
        <div className="mini-artist-text" data-tauri-drag-region>
          {artist}
        </div>
        <div className="mini-title-text" data-tauri-drag-region>
          {title}
        </div>
      </div>

      {/* Playback controls (right) */}
      <div className="mini-controls-row" data-tauri-drag-region="false">
        <button
          type="button"
          className="mini-icon-btn step"
          onClick={handlePrev}
          aria-label="Предыдущий"
        >
          <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor">
            <path d="M6 6h2v12H6zm3.5 6l8.5 6V6z" />
          </svg>
        </button>

        <button
          type="button"
          className="mini-icon-btn play"
          onClick={handlePlayPause}
          aria-label={isPlaying ? "Пауза" : "Воспроизвести"}
        >
          {isPlaying ? (
            <svg width="28" height="28" viewBox="0 0 24 24" fill="currentColor">
              <path d="M6 19h4V5H6v14zm8-14v14h4V5h-4z" />
            </svg>
          ) : (
            <svg width="28" height="28" viewBox="0 0 24 24" fill="currentColor">
              <path d="M8 5v14l11-7z" />
            </svg>
          )}
        </button>

        <button
          type="button"
          className="mini-icon-btn step"
          onClick={handleNext}
          aria-label="Следующий"
        >
          <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor">
            <path d="M6 18l8.5-6L6 6v12zM16 6v12h2V6h-2z" />
          </svg>
        </button>
      </div>
    </div>
  );
};
