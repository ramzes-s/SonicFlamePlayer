import React, { useState } from "react";
import { FolderBrowserModal } from "./FolderBrowserModal";
import { invokeMoveTrack } from "../utils/audioBridge";
import { emit } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";

interface MoveTrackWindowProps {
  filePath: string;
  initialFolder?: string;
}

const norm = (p: string) => p.replace(/[/\\]+/g, "/").replace(/\/+$/, "").toLowerCase();

export const MoveTrackWindow: React.FC<MoveTrackWindowProps> = ({ filePath, initialFolder }) => {
  const [errorMsg, setErrorMsg] = useState<string>("");
  const [moving, setMoving] = useState<boolean>(false);

  const currentFolder = initialFolder || filePath.split(/[/\\]/).slice(0, -1).join("\\");
  const fileName = filePath.split(/[/\\]/).pop() || "";

  const handleClose = async () => {
    try {
      const win = getCurrentWindow();
      await win.close();
    } catch {
      window.close();
    }
  };

  const handleSelectFolder = async (targetFolder: string) => {
    if (!targetFolder || moving) return;

    if (norm(targetFolder) === norm(currentFolder)) {
      setErrorMsg("Трек уже находится в выбранной папке! Выберите другую папку библиотеки.");
      return;
    }

    setMoving(true);
    setErrorMsg("");

    try {
      const newPath = await invokeMoveTrack(filePath, targetFolder);
      try {
        await emit("track-moved", { oldPath: filePath, newPath, targetFolder });
        await emit("tag-editor-move-folder-selected", { oldPath: filePath, newPath, targetFolder });
      } catch (e) {
        console.warn("Failed to emit move events:", e);
      }
      setTimeout(() => {
        handleClose();
      }, 60);
    } catch (err: any) {
      setErrorMsg(`Ошибка перемещения файла: ${err?.message || err}`);
      setMoving(false);
    }
  };

  return (
    <div className="standalone-window move-track-window" style={{ height: "100vh", position: "relative" }}>
      {errorMsg && (
        <div
          style={{
            position: "absolute",
            top: 50,
            left: 20,
            right: 20,
            zIndex: 9999,
            backgroundColor: "rgba(220, 38, 38, 0.95)",
            color: "#ffffff",
            padding: "10px 16px",
            fontSize: 12.5,
            fontWeight: 600,
            display: "flex",
            alignItems: "center",
            justifyContent: "space-between",
            boxShadow: "0 8px 24px rgba(0,0,0,0.8)",
          }}
        >
          <span>{errorMsg}</span>
          <button
            onClick={() => setErrorMsg("")}
            style={{
              background: "transparent",
              border: "none",
              color: "#ffffff",
              cursor: "pointer",
              fontSize: 14,
              fontWeight: 700,
            }}
          >
            ✕
          </button>
        </div>
      )}

      <FolderBrowserModal
        isOpen={true}
        onClose={handleClose}
        initialFolderPath={currentFolder}
        title={`Перемещение трека: ${fileName}`}
        confirmButtonText={moving ? "Перемещение..." : "Переместить сюда"}
        onSelectFolder={handleSelectFolder}
      />
    </div>
  );
};
