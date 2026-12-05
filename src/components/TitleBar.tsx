import React, { useState, useRef, useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  WindowMinimizeIcon,
  WindowCloseIcon,
} from "../assets/icons";
import appIconNoBg from "../assets/icon-nobg.png";
import { invokeMinimizeToMiniWidget } from "../utils/audioBridge";
import "./TitleBar.css";

interface TitleBarProps {
  playlistName?: string;
  trackCount?: number;
  sortMode?: string;
  onSortModeChange?: (mode: string) => void;
  miniWidgetOnMinimize?: boolean;
  syncNotice?: string | null;
  onDismissSyncNotice?: () => void;
}

const SORT_OPTIONS = [
  { value: "artist", label: "По исполнителю" },
  { value: "title", label: "По названию" },
  { value: "newest", label: "По новизне" },
  { value: "shuffle", label: "Перемешать" },
];

export const TitleBar: React.FC<TitleBarProps> = ({
  playlistName = "Недавно добавленные",
  trackCount = 0,
  sortMode = "artist",
  onSortModeChange,
  miniWidgetOnMinimize = false,
  syncNotice = null,
  onDismissSyncNotice,
}) => {
  const [isSortOpen, setIsSortOpen] = useState(false);
  const sortRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const handleOutside = (e: MouseEvent) => {
      if (sortRef.current && !sortRef.current.contains(e.target as Node)) {
        setIsSortOpen(false);
      }
    };
    const handleBlur = () => setIsSortOpen(false);
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setIsSortOpen(false);
    };

    if (isSortOpen) {
      document.addEventListener("mousedown", handleOutside, true);
      document.addEventListener("click", handleOutside, true);
      window.addEventListener("blur", handleBlur);
      window.addEventListener("keydown", handleKey);
    }
    return () => {
      document.removeEventListener("mousedown", handleOutside, true);
      document.removeEventListener("click", handleOutside, true);
      window.removeEventListener("blur", handleBlur);
      window.removeEventListener("keydown", handleKey);
    };
  }, [isSortOpen]);

  const startDrag = async (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest("button, input, select, textarea, a, .titlebar-sort-container, .titlebar-sync-notice")) return;

    try {
      const appWindow = getCurrentWindow();
      await appWindow.startDragging();
    } catch (err) {
      console.warn("startDragging error:", err);
    }
  };

  const handleMinimize = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      if (miniWidgetOnMinimize) {
        await invokeMinimizeToMiniWidget();
        return;
      }
      const appWindow = getCurrentWindow();
      await appWindow.minimize();
    } catch (err) {
      console.error("minimize error:", err);
    }
  };

  const handleClose = async (e: React.MouseEvent) => {
    e.stopPropagation();
    try {
      const appWindow = getCurrentWindow();
      await appWindow.close();
    } catch (err) {
      console.error("close error:", err);
    }
  };

  const currentSortLabel =
    SORT_OPTIONS.find((o) => o.value === sortMode)?.label || "Сортировка";

  return (
    <header
      className="titlebar"
      data-tauri-drag-region
      onMouseDown={startDrag}
    >
      <div className="titlebar-left" data-tauri-drag-region>
        <div className="titlebar-brand" data-tauri-drag-region>
          <img
            src={appIconNoBg}
            alt="SonicFlame Player"
            className="titlebar-icon"
            draggable={false}
          />
          <span className="titlebar-title">SonicFlame Player</span>
        </div>
        <div className="titlebar-status" data-tauri-drag-region>
          <span className="status-name">{playlistName}</span>
          <span className="status-bullet">•</span>
          <span className="status-count">{trackCount}</span>
        </div>
      </div>

      <div className="titlebar-actions">
        {syncNotice && (
          <button
            type="button"
            className="titlebar-sync-notice"
            onClick={onDismissSyncNotice}
            title="Нажмите, чтобы скрыть уведомление"
            data-tauri-drag-region="false"
          >
            <span className="titlebar-sync-text">{syncNotice}</span>
          </button>
        )}
        <div className="titlebar-sort-container" ref={sortRef} data-tauri-drag-region="false">
          {isSortOpen && (
            <div
              onMouseDown={(e) => {
                e.stopPropagation();
                setIsSortOpen(false);
              }}
              onClick={(e) => {
                e.stopPropagation();
                setIsSortOpen(false);
              }}
              data-tauri-drag-region="false"
              style={{
                position: "fixed",
                inset: 0,
                zIndex: 9998,
                backgroundColor: "transparent",
                cursor: "default",
              }}
            />
          )}

          <button
            type="button"
            className={`titlebar-sort-btn ${isSortOpen ? "open" : ""}`}
            onClick={() => setIsSortOpen((prev) => !prev)}
            title="Порядок сортировки плейлиста"
            data-tauri-drag-region="false"
            style={isSortOpen ? { position: "relative", zIndex: 10000 } : undefined}
          >
            <span className="titlebar-sort-label">{currentSortLabel}</span>
            <span className="titlebar-sort-arrow">{isSortOpen ? "▲" : "▼"}</span>
          </button>

          {isSortOpen && (
            <div className="titlebar-sort-dropdown" data-tauri-drag-region="false">
              {SORT_OPTIONS.map((opt) => {
                const isActive = opt.value === sortMode;
                return (
                  <div
                    key={opt.value}
                    className={`titlebar-sort-item ${isActive ? "active" : ""}`}
                    onClick={() => {
                      if (onSortModeChange) {
                        onSortModeChange(opt.value);
                      }
                      setIsSortOpen(false);
                    }}
                    data-tauri-drag-region="false"
                  >
                    <span>{opt.label}</span>
                    {isActive && <span className="titlebar-sort-check">✓</span>}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        <div className="titlebar-window-controls">
          <button
            className="window-btn minimize"
            onClick={handleMinimize}
            title="Свернуть"
            aria-label="Свернуть"
          >
            <WindowMinimizeIcon size={12} />
          </button>
          <button
            className="window-btn close"
            onClick={handleClose}
            title="Закрыть"
            aria-label="Закрыть"
          >
            <WindowCloseIcon size={12} />
          </button>
        </div>
      </div>
    </header>
  );
};
