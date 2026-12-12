import React from "react";
import {
  FolderIcon,
  PlaylistIcon,
  HeartIcon,
  StarIcon,
  ClockIcon,
  BarsIcon,
  EqualizerIcon,
  SettingsIcon,
  YandexMusicIcon,
  FlacDownloaderIcon,
} from "../assets/icons";
import { SidebarTab } from "../types";
import { DiscoveredPluginDto } from "../utils/audioBridge";
import "./Sidebar.css";

interface SidebarProps {
  activeTab: SidebarTab;
  onTabChange: (tab: SidebarTab) => void;
  enabledPlugins?: string[];
  pluginsList?: DiscoveredPluginDto[];
  onOpenPlugin?: (plugin: DiscoveredPluginDto) => void;
  onOpenYmDownloader?: () => void;
  onOpenFlacDownloader?: () => void;
  onOpenEqualizer?: () => void;
  isEqEnabled?: boolean;
  onOpenSettings?: () => void;
  hasUpdateBadge?: boolean;
}

export const Sidebar: React.FC<SidebarProps> = ({
  activeTab,
  onTabChange,
  enabledPlugins = [],
  pluginsList = [],
  onOpenPlugin,
  onOpenYmDownloader,
  onOpenFlacDownloader,
  onOpenEqualizer,
  isEqEnabled = false,
  onOpenSettings,
  hasUpdateBadge = false,
}) => {
  const customSidebarPlugins = pluginsList.filter(
    (p) =>
      p.is_enabled &&
      p.has_ui &&
      p.name !== "ym_downloader" &&
      p.name !== "music_downloader" &&
      Boolean(p.sidebar_icon_svg && p.sidebar_icon_svg.includes("<svg"))
  );

  return (
    <aside className="sidebar">
      {/* Top folder button */}
      <div className="sidebar-group top">
        <button
          className={`sidebar-btn ${activeTab === "folder" ? "active" : ""}`}
          onClick={() => onTabChange("folder")}
          aria-label="Открыть папку"
        >
          <FolderIcon size={20} />
        </button>
      </div>

      <div className="sidebar-divider" />

      {/* Plugins & Tools */}
      <div className="sidebar-group middle">
        {enabledPlugins.includes("ym_downloader") && (
          <button
            className="sidebar-btn"
            onClick={onOpenYmDownloader}
            aria-label="Скачать с Yandex Music"
          >
            <YandexMusicIcon size={20} />
          </button>
        )}
        {enabledPlugins.includes("music_downloader") && (
          <button
            className="sidebar-btn"
            onClick={onOpenFlacDownloader}
            aria-label="Скачать музыку во FLAC"
          >
            <FlacDownloaderIcon size={20} />
          </button>
        )}
        {customSidebarPlugins.map((pl) => {
          const svgUrl = `url("data:image/svg+xml;utf8,${encodeURIComponent(pl.sidebar_icon_svg || "")}")`;
          return (
            <button
              key={pl.name}
              className="sidebar-btn"
              onClick={() => onOpenPlugin?.(pl)}
              aria-label={pl.display_name || pl.name}
              title={pl.display_name || pl.name}
            >
              <span
                style={{
                  display: "inline-block",
                  width: 20,
                  height: 20,
                  backgroundColor: "currentColor",
                  WebkitMaskImage: svgUrl,
                  maskImage: svgUrl,
                  WebkitMaskRepeat: "no-repeat",
                  maskRepeat: "no-repeat",
                  WebkitMaskPosition: "center",
                  maskPosition: "center",
                  WebkitMaskSize: "contain",
                  maskSize: "contain",
                }}
              />
            </button>
          );
        })}
        <button
          className={`sidebar-btn ${activeTab === "playlists" ? "active" : ""}`}
          onClick={() => onTabChange("playlists")}
          aria-label="Плейлисты"
        >
          <PlaylistIcon size={20} />
        </button>
      </div>


      <div className="sidebar-divider" />

      {/* Library views */}
      <div className="sidebar-group bottom">
        <button
          className={`sidebar-btn ${activeTab === "favorites" ? "active" : ""}`}
          onClick={() => onTabChange("favorites")}
          aria-label="Избранное"
        >
          <HeartIcon size={20} />
        </button>
        <button
          className={`sidebar-btn ${activeTab === "top" ? "active" : ""}`}
          onClick={() => onTabChange("top")}
          aria-label="Топ треков"
        >
          <StarIcon size={20} />
        </button>
        <button
          className={`sidebar-btn ${activeTab === "recently_added" ? "active" : ""}`}
          onClick={() => onTabChange("recently_added")}
          aria-label="Недавно добавленные"
        >
          <ClockIcon size={20} />
        </button>
        <button
          className={`sidebar-btn ${activeTab === "library" ? "active" : ""}`}
          onClick={() => onTabChange("library")}
          aria-label="Медиатека"
        >
          <BarsIcon size={20} />
        </button>
      </div>

      <div className="sidebar-spacer" />

      {/* Footer Equalizer & Optional Settings Button */}
      <div className="sidebar-group footer">
        <button
          className={`sidebar-btn ${isEqEnabled ? "eq-active" : ""}`}
          onClick={onOpenEqualizer}
          aria-label="Эквалайзер"
        >
          <EqualizerIcon size={20} />
        </button>
        {onOpenSettings && (
          <button
            className="sidebar-btn sidebar-settings-btn"
            onClick={onOpenSettings}
            aria-label={hasUpdateBadge ? "Настройки (доступно обновление)" : "Настройки"}
            title={hasUpdateBadge ? "Настройки • Доступно обновление" : "Настройки"}
          >
            <SettingsIcon size={20} />
            {hasUpdateBadge && <span className="settings-update-dot" aria-hidden="true" />}
          </button>
        )}
      </div>
    </aside>
  );
};
