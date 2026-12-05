import React, { useState, useEffect } from "react";
import { WindowCloseIcon } from "../assets/icons";
import {
  invokeSearchOnlineCovers,
  OnlineCoverResultDto,
} from "../utils/audioBridge";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface OnlineCoverSearchWindowProps {
  initialQuery?: string;
}

export const OnlineCoverSearchWindow: React.FC<OnlineCoverSearchWindowProps> = ({ initialQuery = "" }) => {
  const [query, setQuery] = useState<string>(initialQuery);
  const [results, setResults] = useState<OnlineCoverResultDto[]>([]);
  const [loading, setLoading] = useState<boolean>(false);

  const handleClose = async () => {
    try {
      const win = getCurrentWindow();
      await win.close();
    } catch {
      window.close();
    }
  };

  const handleSearch = async (targetQuery?: string) => {
    const q = targetQuery !== undefined ? targetQuery : query;
    if (!q.trim()) return;
    setLoading(true);
    try {
      const items = await invokeSearchOnlineCovers(q.trim());
      setResults(items);
    } catch (err) {
      console.warn("Search covers error:", err);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (initialQuery.trim()) {
      handleSearch(initialQuery.trim());
    }
  }, [initialQuery]);

  const handleApply = async (item: OnlineCoverResultDto) => {
    try {
      await emit("tag-editor-apply-cover", { artworkUrl: item.artwork_url });
    } catch (e) {
      console.warn("Failed to emit tag-editor-apply-cover:", e);
    }
    setTimeout(() => {
      handleClose();
    }, 60);
  };

  return (
    <div className="standalone-window online-cover-window" style={{ color: "var(--sf-text-primary)", height: "100vh", display: "flex", flexDirection: "column" }}>
      {/* Header */}
      <div
        className="subwindow-header"
        data-tauri-drag-region
        style={{
          display: "flex",
          alignItems: "center",
          justifyContent: "space-between",
          padding: "8px 10px 8px 18px",
          borderBottom: "1px solid var(--sf-border-subtle)",
          backgroundColor: "transparent",
          userSelect: "none",
        }}
      >
        <span data-tauri-drag-region style={{ fontSize: 14, fontWeight: 700, color: "var(--sf-text-primary)" }}>
          Поиск обложки онлайн (iTunes & Deezer)
        </span>
        <button
          className="subwindow-close-btn"
          onClick={handleClose}
          title="Закрыть"
          aria-label="Закрыть"
        >
          <WindowCloseIcon size={12} />
        </button>
      </div>

      {/* Search Input Bar */}
      <div
        style={{
          display: "flex",
          gap: 8,
          padding: "12px 18px",
          borderBottom: "1px solid var(--sf-border-subtle)",
        }}
      >
        <input
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && handleSearch()}
          placeholder="Исполнитель, альбом или название трека..."
          style={{
            flex: 1,
            backgroundColor: "var(--sf-bg-input)",
            border: "1px solid var(--sf-border-default)",
            padding: "8px 12px",
            color: "var(--sf-text-primary)",
            fontSize: 13,
            outline: "none",
            borderRadius: "var(--sf-radius-xs)",
            fontFamily: "inherit",
          }}
          autoFocus
        />
        <button
          onClick={() => handleSearch()}
          disabled={loading}
          style={{
            backgroundColor: "var(--accent-color, #fbbf24)",
            color: "var(--sf-text-on-accent)",
            border: "none",
            padding: "8px 20px",
            fontSize: 13,
            fontWeight: 700,
            cursor: "pointer",
            borderRadius: "var(--sf-radius-xs)",
            fontFamily: "inherit",
          }}
        >
          {loading ? "Поиск..." : "Найти"}
        </button>
      </div>

      {/* Standardized Results Grid */}
      <div
        style={{
          flex: 1,
          overflowY: "auto",
          padding: 16,
          display: "grid",
          gridTemplateColumns: "repeat(auto-fill, minmax(170px, 1fr))",
          gap: 14,
          alignContent: "start",
          background: "transparent",
        }}
      >
        {loading && (
          <div style={{ gridColumn: "1 / -1", textAlign: "center", padding: "40px 0", color: "var(--sf-text-muted)", fontSize: 13 }}>
            Идет поиск качественных обложек в iTunes и Deezer...
          </div>
        )}

        {!loading && results.length === 0 && (
          <div style={{ gridColumn: "1 / -1", textAlign: "center", padding: "40px 0", color: "var(--sf-text-muted)", fontSize: 13 }}>
            По вашему запросу обложек не найдено. Попробуйте уточнить имя исполнителя или альбома.
          </div>
        )}

        {results.map((item, idx) => (
          <div
            key={idx}
            onClick={() => handleApply(item)}
            title="Кликните для применения этой обложки"
            style={{
              background: "var(--sf-card-bg)",
              border: "1px solid var(--sf-border-subtle)",
              borderRadius: "var(--sf-radius-sm)",
              boxShadow: "var(--sf-card-shadow)",
              padding: 8,
              cursor: "pointer",
              display: "flex",
              flexDirection: "column",
              gap: 8,
              minWidth: 0,
              transition: "background-color 0.28s ease, background 0.28s ease, border-color 0.28s ease, color 0.28s ease",
              boxSizing: "border-box",
            }}
            onMouseEnter={(e) => {
              e.currentTarget.style.borderColor = "var(--accent-color, #fbbf24)";
              e.currentTarget.style.background = "var(--sf-bg-hover)";
            }}
            onMouseLeave={(e) => {
              e.currentTarget.style.borderColor = "var(--sf-border-subtle)";
              e.currentTarget.style.background = "var(--sf-card-bg)";
            }}
          >
            {/* Standardized Fixed 1:1 Thumbnail Container */}
            <div
              style={{
                width: "100%",
                aspectRatio: "1 / 1",
                position: "relative",
                backgroundColor: "var(--sf-bg-input)",
                borderRadius: "var(--sf-radius-xs)",
                overflow: "hidden",
              }}
            >
              <img
                src={item.artwork_url}
                alt={item.album}
                style={{
                  position: "absolute",
                  inset: 0,
                  width: "100%",
                  height: "100%",
                  objectFit: "cover",
                  display: "block",
                }}
                loading="lazy"
              />
            </div>

            {/* Standardized Ellipsis Metadata Rows */}
            <div style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 11, overflow: "hidden" }}>
              <span
                style={{
                  color: "var(--sf-text-primary)",
                  fontWeight: 600,
                  whiteSpace: "nowrap",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                }}
                title={item.title}
              >
                {item.title}
              </span>
              <span
                style={{
                  color: "var(--sf-text-secondary)",
                  whiteSpace: "nowrap",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                }}
                title={item.artist}
              >
                {item.artist}
              </span>
              <span
                style={{
                  color: "var(--sf-text-muted)",
                  whiteSpace: "nowrap",
                  overflow: "hidden",
                  textOverflow: "ellipsis",
                }}
                title={`${item.album} ${item.release_year ? `(${item.release_year})` : ""}`}
              >
                {item.album} {item.release_year ? `(${item.release_year})` : ""}
              </span>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
};
