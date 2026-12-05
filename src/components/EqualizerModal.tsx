import React, { useEffect, useRef, useState } from "react";
import { emit, listen } from "@tauri-apps/api/event";
import { WindowCloseIcon, FlameIcon } from "../assets/icons";
import { invokeGetAllSettings, invokeSaveSetting } from "../utils/audioBridge";
import "./EqualizerModal.css";

export const EQ_FREQUENCIES = [
  "31 Hz",
  "62 Hz",
  "125 Hz",
  "250 Hz",
  "500 Hz",
  "1 kHz",
  "2 kHz",
  "4 kHz",
  "8 kHz",
  "16 kHz",
];

export const EQ_PRESETS: Record<string, number[]> = {
  Flat: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
  Rock: [4.5, 3.0, 1.5, 0.0, -1.0, -0.5, 1.5, 3.0, 4.0, 4.5],
  Metal: [5.5, 4.0, 2.0, -0.5, -2.5, -1.0, 2.0, 4.5, 5.5, 6.0],
  Pop: [-1.0, 1.5, 3.5, 4.0, 3.0, 0.0, -1.0, -1.5, 1.0, 2.0],
  Jazz: [3.0, 2.0, 1.0, 1.5, -1.0, -1.0, 0.0, 1.5, 2.5, 3.0],
  Classical: [4.0, 3.0, 2.5, 2.0, -1.0, -1.0, 0.0, 2.0, 3.0, 3.5],
  Electronic: [5.0, 4.5, 2.0, 0.0, -1.5, 2.0, 1.0, 2.0, 4.5, 5.0],
  Acoustic: [3.5, 2.5, 1.5, 1.0, 1.0, 1.5, 2.5, 3.5, 3.0, 2.5],
  "Bass Boost": [7.0, 6.0, 4.5, 2.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
  Vocal: [-2.0, -1.5, -0.5, 2.0, 4.0, 4.5, 3.0, 1.5, 0.0, -1.0],
};

export interface CustomEqPreset {
  name: string;
  gains: number[];
}

const CUSTOM_PRESETS_SETTING_KEY = "eq_custom_presets";

function parseCustomPresets(raw?: string): CustomEqPreset[] {
  if (!raw) return [];
  try {
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (item): item is CustomEqPreset =>
        Boolean(item) &&
        typeof item.name === "string" &&
        item.name.trim().length > 0 &&
        Array.isArray(item.gains) &&
        item.gains.length === 10
    );
  } catch {
    return [];
  }
}

interface EqualizerModalProps {
  isOpen: boolean;
  onClose: () => void;
  gains: number[];
  isEnabled: boolean;
  isAutoGenre: boolean;
  currentGenre?: string;
  onGainsChange: (newGains: number[]) => void;
  onToggleEnabled: (enabled: boolean) => void;
  onToggleAutoGenre: (enabled: boolean) => void;
}

export const EqualizerModal: React.FC<EqualizerModalProps> = ({
  isOpen,
  onClose,
  gains,
  isEnabled,
  isAutoGenre,
  currentGenre = "",
  onGainsChange,
  onToggleEnabled,
  onToggleAutoGenre,
}) => {
  const [customPresets, setCustomPresets] = useState<CustomEqPreset[]>([]);
  const [isSavingPreset, setIsSavingPreset] = useState<boolean>(false);
  const [newPresetName, setNewPresetName] = useState<string>("");
  const nameInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!isOpen) return;

    invokeGetAllSettings()
      .then((all) => {
        setCustomPresets(parseCustomPresets(all[CUSTOM_PRESETS_SETTING_KEY]));
      })
      .catch(() => {});

    let unlisten: (() => void) | undefined;
    listen<{ presets: CustomEqPreset[] }>("equalizer-custom-presets-changed", (e) => {
      if (Array.isArray(e.payload?.presets)) {
        setCustomPresets(e.payload.presets);
      }
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      if (unlisten) unlisten();
    };
  }, [isOpen]);

  useEffect(() => {
    if (isSavingPreset) {
      nameInputRef.current?.focus();
    }
  }, [isSavingPreset]);

  // Match current gains to built-in or custom preset
  const matchesGains = (presetGains: number[]) =>
    presetGains.every((val, i) => Math.abs(val - (gains[i] ?? 0)) < 0.05);

  const currentPreset = Object.keys(EQ_PRESETS).find((key) => matchesGains(EQ_PRESETS[key])) || "Custom";
  const activeCustomPreset = customPresets.find((p) => matchesGains(p.gains))?.name || null;

  if (!isOpen) return null;

  const persistCustomPresets = async (next: CustomEqPreset[]) => {
    setCustomPresets(next);
    await invokeSaveSetting(CUSTOM_PRESETS_SETTING_KEY, JSON.stringify(next));
    emit("equalizer-custom-presets-changed", { presets: next }).catch(() => {});
  };

  const handleSliderChange = (idx: number, val: number) => {
    const updated = [...gains];
    updated[idx] = val;
    onGainsChange(updated);
  };

  const handleSelectPreset = (presetName: string) => {
    if (EQ_PRESETS[presetName]) {
      onGainsChange([...EQ_PRESETS[presetName]]);
    }
  };

  const handleSelectCustomPreset = (preset: CustomEqPreset) => {
    onGainsChange([...preset.gains]);
  };

  const handleSaveCustomPreset = async () => {
    const trimmed = newPresetName.trim();
    if (!trimmed) return;
    const normalizedGains = Array.from({ length: 10 }, (_, i) => Number((gains[i] ?? 0).toFixed(1)));
    const existingIdx = customPresets.findIndex(
      (p) => p.name.toLowerCase() === trimmed.toLowerCase()
    );
    const next =
      existingIdx >= 0
        ? customPresets.map((p, idx) =>
            idx === existingIdx ? { name: trimmed, gains: normalizedGains } : p
          )
        : [...customPresets, { name: trimmed, gains: normalizedGains }];

    setNewPresetName("");
    setIsSavingPreset(false);
    await persistCustomPresets(next);
  };

  const handleDeleteCustomPreset = async (name: string, e: React.MouseEvent) => {
    e.stopPropagation();
    const next = customPresets.filter((p) => p.name !== name);
    await persistCustomPresets(next);
  };

  const handleReset = () => {
    handleSelectPreset("Flat");
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="eq-modal" onClick={(e) => e.stopPropagation()}>
        {/* Title Bar matching Folder Browser */}
        <div className="eq-modal-titlebar" data-tauri-drag-region>
          <div className="eq-title-left" data-tauri-drag-region>
            <FlameIcon size={16} color="var(--accent-color, #fbbf24)" />
            <span className="eq-title-text">10-Полосный Эквалайзер</span>
          </div>
          <button className="eq-close-btn" onClick={onClose} title="Закрыть" aria-label="Закрыть">
            <WindowCloseIcon size={12} />
          </button>
        </div>

        <div className="eq-modal-content">
          {/* Controls Bar: Master Toggle & Auto-Genre Toggle */}
          <div className="eq-toggles-row">
            <label className="eq-toggle-label">
              <input
                type="checkbox"
                checked={isEnabled}
                onChange={(e) => onToggleEnabled(e.target.checked)}
                className="eq-checkbox"
              />
              <span className="eq-toggle-text">Включить эквалайзер</span>
            </label>

            <label className="eq-toggle-label">
              <input
                type="checkbox"
                checked={isAutoGenre}
                onChange={(e) => onToggleAutoGenre(e.target.checked)}
                className="eq-checkbox"
              />
              <span className="eq-toggle-text">
                Авто-EQ по жанру {currentGenre ? `(${currentGenre})` : ""}
              </span>
            </label>
          </div>

          {/* Built-in Presets List */}
          <div className="eq-presets-bar">
            <span className="eq-preset-lbl">Пресеты:</span>
            <div className="eq-presets-scroll">
              {Object.keys(EQ_PRESETS).map((preset) => (
                <button
                  key={preset}
                  className={`eq-preset-pill ${currentPreset === preset ? "active" : ""}`}
                  onClick={() => handleSelectPreset(preset)}
                >
                  {preset}
                </button>
              ))}
            </div>
            <button className="eq-reset-btn" onClick={handleReset} title="Сбросить все полосы в 0 dB">
              Сброс
            </button>
          </div>

          {/* 10 Vertical Sliders */}
          <div className={`eq-sliders-container ${!isEnabled ? "disabled" : ""}`}>
            {EQ_FREQUENCIES.map((freq, idx) => {
              const gain = gains[idx] ?? 0.0;
              return (
                <div key={freq} className="eq-slider-col">
                  <span className="eq-gain-val">{gain > 0 ? `+${gain.toFixed(1)}` : gain.toFixed(1)}</span>
                  <div className="eq-slider-track">
                    <input
                      type="range"
                      min={-12}
                      max={12}
                      step={0.5}
                      value={gain}
                      disabled={!isEnabled}
                      onChange={(e) => handleSliderChange(idx, parseFloat(e.target.value))}
                      className="eq-v-slider"
                    />
                    <div className="eq-zero-line" />
                  </div>
                  <span className="eq-freq-lbl">{freq}</span>
                </div>
              );
            })}
          </div>

          {/* Custom User Presets Bar */}
          <div className="eq-presets-bar eq-custom-presets-bar">
            <span className="eq-preset-lbl">Мои пресеты:</span>
            {isSavingPreset ? (
              <div className="eq-save-preset-form">
                <input
                  ref={nameInputRef}
                  type="text"
                  className="eq-preset-input"
                  placeholder="Название пресета..."
                  value={newPresetName}
                  maxLength={32}
                  onChange={(e) => setNewPresetName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") handleSaveCustomPreset();
                    else if (e.key === "Escape") {
                      setIsSavingPreset(false);
                      setNewPresetName("");
                    }
                  }}
                />
                <button
                  type="button"
                  className="eq-preset-pill eq-custom-save-confirm"
                  onClick={handleSaveCustomPreset}
                  disabled={!newPresetName.trim()}
                >
                  Сохранить
                </button>
                <button
                  type="button"
                  className="eq-reset-btn"
                  onClick={() => {
                    setIsSavingPreset(false);
                    setNewPresetName("");
                  }}
                >
                  Отмена
                </button>
              </div>
            ) : (
              <>
                <div className="eq-presets-scroll">
                  {customPresets.length === 0 ? (
                    <span className="eq-presets-empty">Нет сохранённых</span>
                  ) : (
                    customPresets.map((preset) => (
                      <div
                        key={preset.name}
                        className={`eq-preset-pill eq-custom-pill ${
                          activeCustomPreset === preset.name ? "active" : ""
                        }`}
                        onClick={() => handleSelectCustomPreset(preset)}
                        role="button"
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            handleSelectCustomPreset(preset);
                          }
                        }}
                      >
                        <span className="eq-custom-pill-name">{preset.name}</span>
                        <button
                          type="button"
                          className="eq-custom-pill-del"
                          onClick={(e) => handleDeleteCustomPreset(preset.name, e)}
                          title={`Удалить «${preset.name}»`}
                          aria-label={`Удалить «${preset.name}»`}
                        >
                          ×
                        </button>
                      </div>
                    ))
                  )}
                </div>
                <button
                  type="button"
                  className="eq-reset-btn eq-save-trigger-btn"
                  onClick={() => setIsSavingPreset(true)}
                  title="Сохранить текущие настройки эквалайзера как пресет"
                >
                  + Сохранить
                </button>
              </>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
