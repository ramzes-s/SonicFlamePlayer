import React, { useRef, useEffect } from "react";
import {
  SettingsIcon,
  SimilarIcon,
  PrevIcon,
  NextIcon,
  PlayIcon,
  PauseIcon,
  RepeatIcon,
  VolumeIcon,
  VolumeMuteIcon,
  HeartIcon,
} from "../assets/icons";
import { formatTime } from "../utils/formatters";
import "./Controls.css";

interface ControlsProps {
  currentTime: number;
  duration: number;
  isPlaying: boolean;
  volume: number; // 0 - 100
  isRepeatActive?: boolean;
  repeatMode?: "off" | "all" | "one";
  isFavorite: boolean;
  onSeek: (seconds: number) => void;
  onTogglePlay: () => void;
  onPrev: () => void;
  onNext: () => void;
  onToggleRepeat: () => void;
  onVolumeChange: (volume: number) => void;
  onToggleFavorite: () => void;
  onOpenSettings?: () => void;
  onFindSimilar?: () => void;
  hasUpdateBadge?: boolean;
  visualizationSlot?: React.ReactNode;
  onVisualizationAnchorReady?: (el: HTMLDivElement | null) => void;
}

export const Controls: React.FC<ControlsProps> = ({
  currentTime,
  duration,
  isPlaying,
  volume,
  isRepeatActive = false,
  repeatMode = isRepeatActive ? "all" : "off",
  isFavorite,
  onSeek,
  onTogglePlay,
  onPrev,
  onNext,
  onToggleRepeat,
  onVolumeChange,
  onToggleFavorite,
  onOpenSettings,
  onFindSimilar,
  hasUpdateBadge = false,
  visualizationSlot,
  onVisualizationAnchorReady,
}) => {
  const visualizationAnchorRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    onVisualizationAnchorReady?.(visualizationAnchorRef.current);
    return () => {
      onVisualizationAnchorReady?.(null);
    };
  }, [onVisualizationAnchorReady]);
  const prevVolumeRef = useRef<number>((() => {
    try {
      const saved = parseInt(localStorage.getItem("sf_prev_volume") || "", 10);
      if (!isNaN(saved) && saved > 0) return Math.min(100, saved);
    } catch {}
    return volume > 0 ? volume : 50;
  })());

  useEffect(() => {
    if (volume > 0) {
      prevVolumeRef.current = volume;
      try {
        localStorage.setItem("sf_prev_volume", String(volume));
      } catch {}
    }
  }, [volume]);

  const progressPercent = duration > 0 ? (currentTime / duration) * 100 : 0;

  const handleSeekChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const val = parseFloat(e.target.value);
    onSeek(val);
  };

  const handleSeekWrapperClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (duration <= 0) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    onSeek(ratio * duration);
  };

  const handleVolumeChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const val = parseInt(e.target.value, 10);
    if (val > 0) {
      prevVolumeRef.current = val;
      try {
        localStorage.setItem("sf_prev_volume", String(val));
      } catch {}
    }
    onVolumeChange(val);
  };

  const handleToggleMute = () => {
    if (volume > 0) {
      prevVolumeRef.current = volume;
      try {
        localStorage.setItem("sf_prev_volume", String(volume));
      } catch {}
      onVolumeChange(0);
    } else {
      const restore = prevVolumeRef.current > 0 ? prevVolumeRef.current : 50;
      onVolumeChange(restore);
    }
  };

  return (
    <footer className="controls-bar">
      {/* 1. Seek progress bar row */}
      <div className="seek-row">
        <span className="time-lbl current">{formatTime(currentTime)}</span>

        <div className="seek-bar-wrapper" onClick={handleSeekWrapperClick}>
          <input
            type="range"
            min={0}
            max={duration || 100}
            step={0.1}
            value={currentTime}
            onChange={handleSeekChange}
            onClick={(e) => e.stopPropagation()}
            className="seek-slider"
            style={{
              background: `linear-gradient(to right, var(--sf-seek-color, var(--accent-color, #fbbf24)) 0%, var(--sf-seek-color, var(--accent-color, #fbbf24)) ${progressPercent}%, var(--sf-loader-track, rgba(255, 255, 255, 0.15)) ${progressPercent}%, var(--sf-loader-track, rgba(255, 255, 255, 0.15)) 100%)`,
            }}
            aria-label="Позиция воспроизведения"
          />
        </div>

        <span className="time-lbl total">{formatTime(duration)}</span>
      </div>

      {/* 2. Left-aligned transport and action buttons row matching SonicFlame Player */}
      <div className="transport-row">
        {/* Settings button */}
        <button
          className="ctrl-btn settings"
          onClick={onOpenSettings}
          aria-label={hasUpdateBadge ? "Настройки (доступно обновление)" : "Настройки"}
          title={hasUpdateBadge ? "Настройки • Доступно обновление" : "Настройки"}
        >
          <SettingsIcon size={24} color="currentColor" />
          {hasUpdateBadge && <span className="settings-update-dot" aria-hidden="true" />}
        </button>

        {/* 60px gap */}
        <div className="transport-gap-60" />

        {/* Similar tracks wand button */}
        <button
          className="ctrl-btn similar"
          onClick={onFindSimilar}
          aria-label="Похожие треки"
        >
          <SimilarIcon size={22} color="currentColor" />
        </button>

        {/* 48px gap */}
        <div className="transport-gap-48" />

        {/* Previous track */}
        <button
          className="ctrl-btn prev"
          onClick={onPrev}
          aria-label="Предыдущий трек"
        >
          <PrevIcon size={25} color="currentColor" />
        </button>

        {/* 10px gap */}
        <div className="transport-gap-10" />

        {/* Play / Pause circular button (52px) */}
        <button
          className="play-pause-btn"
          onClick={onTogglePlay}
          aria-label={isPlaying ? "Пауза" : "Воспроизведение"}
        >
          {isPlaying ? (
            <PauseIcon size={52} color="currentColor" />
          ) : (
            <PlayIcon size={52} color="currentColor" />
          )}
        </button>

        {/* 10px gap */}
        <div className="transport-gap-10" />

        {/* Next track */}
        <button
          className="ctrl-btn next"
          onClick={onNext}
          aria-label="Следующий трек"
        >
          <NextIcon size={25} color="currentColor" />
        </button>

        {/* 48px gap */}
        <div className="transport-gap-48" />

        {/* Repeat button with 3 states (off, all, one) */}
        <button
          className={`ctrl-btn repeat ${repeatMode !== "off" ? "active" : ""}`}
          onClick={onToggleRepeat}
          aria-label="Повтор"
        >
          <div style={{ position: "relative", display: "inline-flex", alignItems: "center", justifyContent: "center" }}>
            <RepeatIcon
              size={20}
              color={repeatMode !== "off" ? "var(--accent-color, #fbbf24)" : "var(--sf-text-muted, rgba(255, 255, 255, 0.45))"}
            />
            {repeatMode === "one" && (
              <span
                style={{
                  position: "absolute",
                  fontSize: "9px",
                  fontWeight: 900,
                  color: "var(--accent-color, #fbbf24)",
                  top: "50%",
                  left: "50%",
                  transform: "translate(-50%, -50%)",
                  pointerEvents: "none",
                  lineHeight: 1,
                  userSelect: "none",
                }}
              >
                1
              </span>
            )}
          </div>
        </button>

        {/* Invisible stretch container & DOM anchor reserved for future visualizations */}
        <div
          id="controls-visualization-anchor"
          ref={visualizationAnchorRef}
          className="transport-stretch controls-visualization-slot"
          data-slot="transport-visualization"
          aria-hidden={!visualizationSlot}
        >
          {visualizationSlot}
        </div>

        {/* Volume controls */}
        <div className="volume-group">
          <button
            className="ctrl-btn volume-icon"
            onClick={handleToggleMute}
            aria-label={volume === 0 ? "Включить звук" : "Выключить звук"}
          >
            {volume === 0 ? (
              <VolumeMuteIcon size={22} color="var(--sf-text-muted)" />
            ) : (
              <VolumeIcon size={22} color="currentColor" />
            )}
          </button>
          <input
            type="range"
            min={0}
            max={100}
            value={volume}
            onChange={handleVolumeChange}
            className="volume-slider"
            style={{
              background: `linear-gradient(to right, var(--sf-controls-color, var(--sf-text-primary)) 0%, var(--sf-controls-color, var(--sf-text-primary)) ${volume}%, var(--sf-loader-track, rgba(255, 255, 255, 0.2)) ${volume}%, var(--sf-loader-track, rgba(255, 255, 255, 0.2)) 100%)`,
            }}
            title={`Громкость: ${volume}%`}
            aria-label="Громкость"
          />
        </div>

        {/* Spacing before heart button */}
        <div className="transport-gap-heart" />

        {/* Large favorite heart button */}
        <button
          className={`large-heart-btn ${isFavorite ? "active" : ""}`}
          onClick={onToggleFavorite}
          aria-label="В избранное"
        >
          <HeartIcon
            size={32}
            color={isFavorite ? "var(--sf-controls-color, var(--sf-text-primary))" : "var(--sf-text-muted)"}
            filled={isFavorite}
          />
        </button>
      </div>
    </footer>
  );
};
