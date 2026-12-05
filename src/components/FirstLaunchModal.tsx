import React, { useState, useEffect } from "react";
import { FolderIcon } from "../assets/icons";
import {
  invokePickFolder,
  invokeStartBackgroundScan,
  ScanProgressPayload,
} from "../utils/audioBridge";
import { listen } from "@tauri-apps/api/event";
import "./FirstLaunchModal.css";

interface FirstLaunchModalProps {
  isOpen: boolean;
  onCompleted: (folderPath: string) => void;
}

export const FirstLaunchModal: React.FC<FirstLaunchModalProps> = ({
  isOpen,
  onCompleted,
}) => {
  const [selectedPath, setSelectedPath] = useState<string>("");
  const [isScanning, setIsScanning] = useState<boolean>(false);
  const [progress, setProgress] = useState<ScanProgressPayload | null>(null);
  const [statusMessage, setStatusMessage] = useState<string>("");

  useEffect(() => {
    if (!isOpen) return;

    let unlistenProgress: (() => void) | undefined;
    let unlistenCompleted: (() => void) | undefined;

    (async () => {
      unlistenProgress = await listen<ScanProgressPayload>("scan-progress", (event) => {
        setIsScanning(true);
        setProgress(event.payload);
      });

      unlistenCompleted = await listen<any>("scan-completed", (event) => {
        setIsScanning(false);
        const { total_found, updated, elapsed_ms } = event.payload || {};
        setStatusMessage(
          `Сканирование успешно завершено! Найдено ${total_found ?? 0} треков (обновлено ${updated ?? 0}) за ${(
            (elapsed_ms || 0) / 1000
          ).toFixed(1)}с.`
        );
        setTimeout(() => {
          onCompleted(selectedPath);
        }, 1200);
      });
    })();

    return () => {
      if (unlistenProgress) unlistenProgress();
      if (unlistenCompleted) unlistenCompleted();
    };
  }, [isOpen, onCompleted, selectedPath]);

  if (!isOpen) return null;

  const handleBrowse = async () => {
    const picked = await invokePickFolder();
    if (picked) {
      setSelectedPath(picked);
      setStatusMessage("");
    }
  };

  const handleStartScan = async () => {
    if (!selectedPath) return;
    setIsScanning(true);
    setStatusMessage("Запуск фонового сканирования библиотеки...");
    setProgress({ phase: "discovering", scanned: 0, total: 0, current_file: "Поиск файлов..." });

    try {
      await invokeStartBackgroundScan(selectedPath);
    } catch (err) {
      setStatusMessage(`Ошибка: ${err}`);
      setIsScanning(false);
    }
  };

  const percent =
    progress && progress.total > 0
      ? Math.min(100, Math.round((progress.scanned / progress.total) * 100))
      : null;

  return (
    <div className="first-launch-overlay">
      <div className="first-launch-dialog">
        {/* Header */}
        <div className="first-launch-header">
          <div className="first-launch-logo">SF</div>
          <h2 className="first-launch-title">Добро пожаловать в SonicFlame Player</h2>
        </div>

        {/* Clear Mandatory Annotation */}
        <div className="first-launch-annotation">
          <p>
            Требуется выбрать основную папку с музыкой. Она будет просканирована и проиндексирована, это займет некоторое время (в зависимости от количества треков в библиотеке).
          </p>
        </div>

        {/* Folder Selection Controls */}
        <div className="first-launch-picker-box">
          <label className="first-launch-label">Основная папка с музыкой:</label>
          <div className="first-launch-input-row">
            <input
              type="text"
              value={selectedPath}
              onChange={(e) => setSelectedPath(e.target.value)}
              placeholder="Нажмите «Обзор...» для выбора папки коллекции"
              className="first-launch-path-input"
              disabled={isScanning}
            />
            <button
              className="first-launch-browse-btn"
              onClick={handleBrowse}
              disabled={isScanning}
            >
              <FolderIcon size={16} />
              Обзор...
            </button>
          </div>
        </div>

        {/* Scanning Progress */}
        {isScanning && progress && (
          <div className="first-launch-progress-box">
            <div className="first-launch-progress-labels">
              <span className="first-launch-phase">
                {progress.phase === "discovering"
                  ? "Поиск аудиофайлов в папках..."
                  : `Индексация тегов: ${progress.scanned.toLocaleString()} / ${progress.total.toLocaleString()} треков`}
              </span>
              {percent !== null && <span className="first-launch-percent">{percent}%</span>}
            </div>
            <div className="first-launch-track-bar">
              <div
                className={`first-launch-fill-bar ${progress.phase === "discovering" ? "indeterminate" : ""}`}
                style={{ width: percent !== null ? `${percent}%` : "100%" }}
              />
            </div>
            {progress.current_file && (
              <span className="first-launch-current-file" title={progress.current_file}>
                {progress.current_file}
              </span>
            )}
          </div>
        )}

        {statusMessage && !isScanning && (
          <div className="first-launch-status-msg">
            {statusMessage}
          </div>
        )}

        {/* Action Button */}
        <div className="first-launch-footer">
          <button
            className="first-launch-confirm-btn"
            onClick={handleStartScan}
            disabled={isScanning || !selectedPath.trim()}
          >
            {isScanning ? "Идет индексация..." : "Создать библиотеку и начать"}
          </button>
        </div>
      </div>
    </div>
  );
};