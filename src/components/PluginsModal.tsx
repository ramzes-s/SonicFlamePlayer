import React, { useState, useEffect } from "react";
import { WindowCloseIcon, SettingsIcon, FolderIcon } from "../assets/icons";
import {
  invokeGetPlugins,
  invokeTogglePlugin,
  invokeOpenPluginsFolder,
  DiscoveredPluginDto,
} from "../utils/audioBridge";
import "./PluginsModal.css";

interface PluginsModalProps {
  isOpen: boolean;
  onClose: () => void;
}

export const PluginsModal: React.FC<PluginsModalProps> = ({ isOpen, onClose }) => {
  const [plugins, setPlugins] = useState<DiscoveredPluginDto[]>([]);
  const [loading, setLoading] = useState<boolean>(true);

  const loadPlugins = async () => {
    setLoading(true);
    const list = await invokeGetPlugins();
    setPlugins(list);
    setLoading(false);
  };

  useEffect(() => {
    if (isOpen) {
      loadPlugins();
    }
  }, [isOpen]);

  if (!isOpen) return null;

  const handleToggle = async (plugin: DiscoveredPluginDto) => {
    const nextState = !plugin.is_enabled;
    await invokeTogglePlugin(plugin.name, nextState);
    setPlugins((prev) =>
      prev.map((p) => (p.name === plugin.name ? { ...p, is_enabled: nextState } : p))
    );
  };

  return (
    <div className="plugins-modal-overlay" onClick={onClose}>
      <div className="plugins-modal-window" onClick={(e) => e.stopPropagation()}>
        {/* Header */}
        <div className="plugins-modal-header">
          <div className="plugins-header-title">
            <SettingsIcon size={20} color="var(--accent-color, #fbbf24)" />
            <span>Управление внешними плагинами</span>
          </div>
          <button className="plugins-close-btn" onClick={onClose} aria-label="Закрыть">
            <WindowCloseIcon size={14} />
          </button>
        </div>

        {/* Content */}
        <div className="plugins-modal-content">
          <div className="plugins-toolbar">
            <div className="plugins-desc-note">
              Плагины изолированы в папке <code>plugins/</code> и подключаются при запуске плеера.
            </div>
            <button className="open-folder-btn" onClick={invokeOpenPluginsFolder}>
              <FolderIcon size={16} />
              <span>Открыть папку плагинов</span>
            </button>
          </div>

          <div className="plugins-list">
            {loading && <div className="plugins-empty">Поиск плагинов...</div>}
            {!loading && plugins.length === 0 && (
              <div className="plugins-empty">
                В папке <code>plugins/</code> не найдено плагинов с <code>plugin.json</code>.
              </div>
            )}
            {!loading &&
              plugins.map((pl) => (
                <div key={pl.name} className="plugin-card">
                  <div className="plugin-info-block">
                    <div className="plugin-title-row">
                      <span className="plugin-name">{pl.display_name}</span>
                      <span className="plugin-version">v{pl.version}</span>
                      {pl.author && <span className="plugin-author">({pl.author})</span>}
                    </div>
                    <div className="plugin-description">{pl.description || "Без описания"}</div>
                    <div className="plugin-path">{pl.folder_path}</div>
                  </div>

                  <div className="plugin-action-block">
                    <label className="plugin-switch" title={pl.is_enabled ? "Отключить плагин" : "Включить плагин"}>
                      <input
                        type="checkbox"
                        checked={pl.is_enabled}
                        onChange={() => handleToggle(pl)}
                      />
                      <span className="switch-slider" />
                    </label>
                  </div>
                </div>
              ))}
          </div>
        </div>
      </div>
    </div>
  );
};
