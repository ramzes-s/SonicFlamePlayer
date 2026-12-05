import React, { useState, useEffect } from "react";
import { WindowCloseIcon, FlameIcon } from "../assets/icons";
import {
  invokeSearchOnlineTrackMatches,
  OnlineTrackSearchResult,
} from "../utils/audioBridge";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface OnlineTrackSearchWindowProps {
  initialArtist?: string;
  initialTitle?: string;
  initialAlbum?: string;
  initialDuration?: string;
}

export const OnlineTrackSearchWindow: React.FC<OnlineTrackSearchWindowProps> = ({
  initialArtist = "",
  initialTitle = "",
  initialAlbum = "",
  initialDuration = "",
}) => {
  const [query, setQuery] = useState<string>(`${initialArtist} ${initialTitle}`.trim());
  const [results, setResults] = useState<OnlineTrackSearchResult[]>([]);
  const [loading, setLoading] = useState<boolean>(false);

  const handleClose = async () => {
    try {
      const win = getCurrentWindow();
      await win.close();
    } catch {
      window.close();
    }
  };

  const handleSearch = async (customQuery?: string) => {
    const q = customQuery !== undefined ? customQuery : query;
    if (!q.trim()) return;
    setLoading(true);

    // If query was typed manually in input
    let art = initialArtist;
    let tit = q.trim();
    if (customQuery === undefined && q.trim()) {
      art = "";
      tit = q.trim();
    }

    try {
      const items = await invokeSearchOnlineTrackMatches(art, tit, initialDuration, initialAlbum);
      setResults(items);
    } catch (err) {
      console.warn("Search metadata error:", err);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    const combined = `${initialArtist} ${initialTitle}`.trim();
    if (combined) {
      setQuery(combined);
      setLoading(true);
      invokeSearchOnlineTrackMatches(initialArtist, initialTitle, initialDuration, initialAlbum)
        .then((items) => setResults(items))
        .catch((err) => console.warn(err))
        .finally(() => setLoading(false));
    }
  }, [initialArtist, initialTitle, initialAlbum, initialDuration]);

  const handleApply = async (item: OnlineTrackSearchResult) => {
    try {
      await emit("tag-editor-apply-metadata", { item });
    } catch (e) {
      console.warn("Failed to emit tag-editor-apply-metadata:", e);
    }
    setTimeout(() => {
      handleClose();
    }, 60);
  };

  return (
    <div
      className="standalone-window online-track-window"
      style={{
        color: "var(--sf-text-primary)",
        height: "100vh",
        display: "flex",
        flexDirection: "column",
      }}
    >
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
        <div data-tauri-drag-region style={{ display: "flex", alignItems: "center", gap: 8 }}>
          <FlameIcon size={18} color="#f97316" />
          <span data-tauri-drag-region style={{ fontSize: 14, fontWeight: 700, color: "var(--sf-text-primary)" }}>
            Результаты поиска данных трека онлайн
          </span>
        </div>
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
          placeholder="Исполнитель и название трека..."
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

      {/* Results Scroll Area with Match Cards */}
      <div
        style={{
          flex: 1,
          overflowY: "auto",
          padding: 0,
          display: "flex",
          flexDirection: "column",
          gap: 0,
          background: "transparent",
        }}
      >
        {loading && (
          <div style={{ textAlign: "center", padding: "40px 0", color: "var(--sf-text-muted)", fontSize: 13 }}>
            Идет поиск точных совпадений в iTunes и Deezer...
          </div>
        )}

        {!loading && results.length === 0 && (
          <div style={{ textAlign: "center", padding: "40px 0", color: "var(--sf-text-muted)", fontSize: 13 }}>
            По вашему запросу совпадений не найдено.
          </div>
        )}

        {results.map((item, idx) => {
          const isPerfect = item.match_percentage === 100;
          return (
            <div
              key={idx}
              className="track-search-result-row"
              style={{
                backgroundColor: "transparent",
                borderBottom: "1px solid var(--sf-border-subtle)",
                padding: "8px 12px",
                display: "flex",
                flexDirection: "column",
                gap: 6,
                boxSizing: "border-box",
                transition: "background-color 0.28s ease, color 0.28s ease",
              }}
              onMouseEnter={(e) => {
                e.currentTarget.style.backgroundColor = "var(--sf-bg-hover)";
              }}
              onMouseLeave={(e) => {
                e.currentTarget.style.backgroundColor = "transparent";
              }}
            >
              {/* Top Row: Cover Art (126x126, 1.5x bigger) + Track Details */}
              <div style={{ display: "flex", gap: 10, alignItems: "flex-start" }}>
                <div
                  style={{
                    width: 126,
                    height: 126,
                    flexShrink: 0,
                    backgroundColor: "var(--sf-bg-input)",
                    border: "1px solid var(--sf-border-subtle)",
                    borderRadius: "var(--sf-radius-xs)",
                    overflow: "hidden",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                  }}
                >
                  {item.artwork_url ? (
                    <img
                      src={item.artwork_url}
                      alt={item.album}
                      style={{ width: "100%", height: "100%", objectFit: "cover" }}
                    />
                  ) : (
                    <span style={{ color: "var(--sf-text-dim)", fontSize: 32 }}>♪</span>
                  )}
                </div>

                {/* Right Details */}
                <div style={{ flex: 1, display: "flex", flexDirection: "column", gap: 3, minWidth: 0, paddingTop: 2 }}>
                  <div
                    style={{
                      fontSize: 14,
                      fontWeight: 700,
                      color: isPerfect ? "var(--accent-color, #fbbf24)" : "var(--sf-text-primary)",
                      whiteSpace: "nowrap",
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                    }}
                  >
                    {item.artist} — {item.title}
                  </div>

                  {item.album && (
                    <div style={{ fontSize: 13.5, color: "var(--sf-text-secondary)", whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
                      Альбом: {item.album}
                    </div>
                  )}

                  <div style={{ fontSize: 13, color: "var(--sf-text-secondary)" }}>
                    {[
                      item.year ? String(item.year) : null,
                      item.duration_formatted || null,
                      item.genre || null,
                    ]
                      .filter(Boolean)
                      .join("  •  ")}
                  </div>

                  {item.match_details && item.match_details.length > 0 && (
                    <div style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap", fontSize: 13, color: "var(--sf-text-secondary)", marginTop: 4 }}>
                      {item.match_details.map((d, dIdx) => (
                        <span key={dIdx}>
                          <span style={{ color: "var(--accent-color, #fbbf24)", marginRight: 3 }}>✓</span>
                          {d}
                        </span>
                      ))}
                    </div>
                  )}
                </div>
              </div>

              {/* Bottom Action Line: "Подходит" under cover (left), "% совпадения" right next to it, source on right edge */}
              <div
                style={{
                  display: "flex",
                  alignItems: "center",
                  justifyContent: "space-between",
                  width: "100%",
                  gap: 10,
                }}
              >
                <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
                  <button
                    onClick={() => handleApply(item)}
                    className="track-apply-btn"
                    style={{
                      width: 126,
                      padding: "4px 10px",
                      backgroundColor: "var(--sf-bg-elevated)",
                      color: "var(--sf-text-primary)",
                      border: "1px solid var(--sf-border-default)",
                      fontSize: 12,
                      fontWeight: 600,
                      cursor: "pointer",
                      borderRadius: "var(--sf-radius-xs)",
                      fontFamily: "inherit",
                      transition: "color 0.28s ease, background-color 0.28s ease, border-color 0.28s ease",
                      textAlign: "center",
                      flexShrink: 0,
                    }}
                    onMouseEnter={(e) => {
                      e.currentTarget.style.color = "var(--accent-color, #fbbf24)";
                      e.currentTarget.style.backgroundColor = "var(--sf-bg-hover)";
                    }}
                    onMouseLeave={(e) => {
                      e.currentTarget.style.color = "var(--sf-text-primary)";
                      e.currentTarget.style.backgroundColor = "var(--sf-bg-elevated)";
                    }}
                    title="Применить эти теги и обложку к треку"
                  >
                    ✔ Подходит
                  </button>

                  <span
                    style={{
                      fontSize: 12,
                      fontWeight: 600,
                      color: "var(--sf-text-secondary)",
                      whiteSpace: "nowrap",
                    }}
                  >
                    Совпадение: {item.match_percentage}%
                  </span>
                </div>

                <span
                  style={{
                    fontSize: 11.5,
                    fontWeight: 600,
                    color: "var(--sf-text-muted)",
                    whiteSpace: "nowrap",
                  }}
                >
                  {item.source}
                </span>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
};
