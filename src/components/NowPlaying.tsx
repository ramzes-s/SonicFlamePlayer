import React, { useState, useEffect, useRef } from "react";
import { Track } from "../types";
import { MoodStarIcon, HeartIcon } from "../assets/icons";
import { extractAccentColorFromImage } from "../utils/colorExtractor";
import defaultCover from "../assets/default_cover.jpg";
import "./NowPlaying.css";

interface NowPlayingProps {
  track?: Track | null;
  isCoverLoading?: boolean;
  onAccentExtracted?: (colorHex: string | null) => void;
  onCoverClick?: () => void;
  isFavorite?: boolean;
  onToggleFavorite?: () => void;
  visualizationSlot?: React.ReactNode;
}

const SAFETY_FALLBACK_DELAY_MS = 3500;
const FADE_DURATION_MS = 450;

export const NowPlaying: React.FC<NowPlayingProps> = ({
  track,
  isCoverLoading = false,
  onAccentExtracted,
  onCoverClick,
  isFavorite = false,
  onToggleFavorite,
  visualizationSlot,
}) => {
  const [displayedCover, setDisplayedCover] = useState<string>(track?.coverUrl || defaultCover);
  const [incomingCover, setIncomingCover] = useState<string | null>(null);
  const [isFading, setIsFading] = useState<boolean>(false);

  const displayedCoverRef = useRef<string>(displayedCover);
  displayedCoverRef.current = displayedCover;

  const incomingCoverRef = useRef<string | null>(incomingCover);
  incomingCoverRef.current = incomingCover;

  const onAccentExtractedRef = useRef(onAccentExtracted);
  onAccentExtractedRef.current = onAccentExtracted;

  const currentTrackPathRef = useRef<string | null | undefined>(track?.filePath);
  const versionRef = useRef<number>(0);
  const fadeTimeoutRef = useRef<number | null>(null);

  const title = track?.title || "SonicFlame Player";
  const artist = track?.artist || "Выберите трек из плейлиста";
  const album = track?.album || "";

  useEffect(() => {
    const targetPath = track?.filePath;
    const targetUrl = track?.coverUrl || "";

    // If the exact cover is already displayed and no other transition is active, do nothing
    if (
      targetUrl &&
      targetUrl === displayedCoverRef.current &&
      !incomingCoverRef.current &&
      currentTrackPathRef.current === targetPath
    ) {
      return;
    }

    currentTrackPathRef.current = targetPath;
    versionRef.current += 1;
    const currentVersion = versionRef.current;

    let cancelled = false;
    let activeImg: HTMLImageElement | null = null;
    let fallbackTimer: number | null = null;

    const clearPendingFade = () => {
      if (fadeTimeoutRef.current !== null) {
        window.clearTimeout(fadeTimeoutRef.current);
        fadeTimeoutRef.current = null;
      }
    };

    const executeTransitionTo = (targetCover: string) => {
      if (cancelled || versionRef.current !== currentVersion) return;
      if (targetCover === displayedCoverRef.current && !incomingCoverRef.current) {
        return;
      }
      clearPendingFade();

      const img = new Image();
      activeImg = img;

      const triggerCrossfade = () => {
        if (cancelled || versionRef.current !== currentVersion) return;

        if (onAccentExtractedRef.current) {
          if (targetCover === defaultCover) {
            onAccentExtractedRef.current?.(null);
          } else {
            extractAccentColorFromImage(img)
              .then((extracted) => {
                if (!cancelled && versionRef.current === currentVersion) {
                  onAccentExtractedRef.current?.(extracted ? extracted.hex : null);
                }
              })
              .catch(() => {
                if (!cancelled && versionRef.current === currentVersion) {
                  onAccentExtractedRef.current?.(null);
                }
              });
          }
        }

        setIncomingCover(targetCover);
        setIsFading(false);

        requestAnimationFrame(() => {
          requestAnimationFrame(() => {
            if (cancelled || versionRef.current !== currentVersion) return;
            setIsFading(true);

            clearPendingFade();
            fadeTimeoutRef.current = window.setTimeout(() => {
              fadeTimeoutRef.current = null;
              if (!cancelled && versionRef.current === currentVersion) {
                setDisplayedCover(targetCover);
                setIncomingCover(null);
                setIsFading(false);
              }
            }, FADE_DURATION_MS + 50);
          });
        });
      };

      img.onload = triggerCrossfade;
      img.onerror = () => {
        if (cancelled || versionRef.current !== currentVersion) return;
        if (targetCover !== defaultCover) {
          executeTransitionTo(defaultCover);
        }
      };
      img.src = targetCover;

      if (img.complete && img.naturalWidth > 0) {
        img.onload = null;
        img.onerror = null;
        triggerCrossfade();
      }
    };

    if (targetUrl) {
      executeTransitionTo(targetUrl);
    } else if (!targetPath || !isCoverLoading) {
      // No async cover request in flight: fall back immediately to default cover
      executeTransitionTo(defaultCover);
    } else {
      // Wait for async embedded cover load instead of racing against an arbitrary 420ms cutoff
      fallbackTimer = window.setTimeout(() => {
        if (!cancelled && versionRef.current === currentVersion) {
          executeTransitionTo(defaultCover);
        }
      }, SAFETY_FALLBACK_DELAY_MS);
    }

    return () => {
      cancelled = true;
      if (fallbackTimer !== null) {
        window.clearTimeout(fallbackTimer);
      }
      if (activeImg) {
        activeImg.onload = null;
        activeImg.onerror = null;
      }
    };
  }, [track?.filePath, track?.coverUrl, isCoverLoading]);

  useEffect(() => {
    return () => {
      if (fadeTimeoutRef.current) {
        window.clearTimeout(fadeTimeoutRef.current);
      }
    };
  }, []);

  return (
    <div className="now-playing-panel">
      {onToggleFavorite && (
        <button
          type="button"
          className={`forest-vinyl-heart-btn ${isFavorite ? "active" : ""}`}
          onClick={onToggleFavorite}
          aria-label="Добавить в избранное"
        >
          <HeartIcon
            size={19}
            filled={isFavorite}
            color={isFavorite ? "var(--accent-color, #10b981)" : "currentColor"}
          />
        </button>
      )}
      {/* Ambient Blur Glow - Base */}
      <div
        className="ambient-glow ambient-glow-base"
        style={{ backgroundImage: `url(${displayedCover})` }}
        aria-hidden="true"
      />

      {/* Ambient Blur Glow - Incoming */}
      {incomingCover && (
        <div
          className={`ambient-glow ambient-glow-incoming ${isFading ? "fading-in" : ""}`}
          style={{ backgroundImage: `url(${incomingCover})` }}
          aria-hidden="true"
        />
      )}

      {/* Optional top visualization slot (used by Monochrome Noir theme) */}
      {visualizationSlot && (
        <div className="mono-vis-slot">
          {visualizationSlot}
        </div>
      )}

      {/* Album Artwork */}
      <div className="cover-wrapper">
        {/* Main Cover Image */}
        <div
          className="cover-frame"
          onClick={() => {
            if (track && onCoverClick) onCoverClick();
          }}
          style={track && onCoverClick ? { cursor: "pointer" } : undefined}
        >
          <img
            src={displayedCover}
            alt={`${artist} - ${title}`}
            className="cover-img cover-img-base"
          />

          {incomingCover && (
            <img
              key={incomingCover}
              src={incomingCover}
              alt={`${artist} - ${title}`}
              className={`cover-img cover-img-incoming ${isFading ? "fading-in" : ""}`}
            />
          )}

          {/* Mood / Rating Star badge */}
          {track?.moodStar && (
            <div className="mood-star-badge" title="Mood rating">
              <MoodStarIcon size={24} color="#f59e0b" />
            </div>
          )}
        </div>
      </div>

      {/* Track Metadata Info */}
      <div className="track-details">
        <h2 className="track-title">
          {title}
        </h2>
        <div className="track-artist">
          {artist}
        </div>
        {album && (
          <div className="track-album">
            {album}
          </div>
        )}
      </div>
    </div>
  );
};
