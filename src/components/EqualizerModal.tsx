import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { emit, listen } from "@tauri-apps/api/event";
import { WindowCloseIcon, FlameIcon } from "../assets/icons";
import {
  invokeGetAllGenres,
  invokeGetAllSettings,
  invokeSaveSetting,
} from "../utils/audioBridge";
import { computeDropdownPlacement, DropdownPlacement } from "../utils/dropdownPosition";
import {
  ACTIVE_PRESET_SETTING_KEY,
  CUSTOM_PRESETS_SETTING_KEY,
  CustomEqPreset,
  DEFAULT_GAINS_SETTING_KEY,
  DEFAULT_PRESET_SETTING_KEY,
  EQ_FREQUENCIES,
  EQ_PRESETS,
  EqActivePresetId,
  EqPresetRefType,
  GENRE_MAPPINGS_SETTING_KEY,
  GenreEqMapping,
  gainsMatch,
  getPresetGroupKey,
  groupMappingsByPreset,
  inferInitialActivePreset,
  MAX_CUSTOM_EQ_PRESETS,
  normalizeEqGains,
  parseCustomEqPresets,
  parseGenreEqMappings,
  PresetGenreGroup,
  resolveDefaultPresetState,
  STANDARD_EQ_GENRES,
} from "../utils/eqPresets";
import "./EqualizerModal.css";

export { EQ_FREQUENCIES, EQ_PRESETS };
export type { CustomEqPreset, GenreEqMapping };

interface EqDropdownOption {
  value: string;
  label: string;
  badge?: string;
}

interface EqSelectDropdownProps {
  value: string;
  placeholder: string;
  options: EqDropdownOption[];
  onChange: (value: string) => void;
  searchable?: boolean;
  allowCustomValue?: boolean;
  searchPlaceholder?: string;
  className?: string;
}

const EqSelectDropdown: React.FC<EqSelectDropdownProps> = ({
  value,
  placeholder,
  options,
  onChange,
  searchable = false,
  allowCustomValue = false,
  searchPlaceholder = "Поиск...",
  className = "",
}) => {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [placement, setPlacement] = useState<DropdownPlacement | null>(null);
  const triggerRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const filteredOptions = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return options;
    return options.filter((opt) => opt.label.toLowerCase().includes(q));
  }, [options, query]);

  const updatePlacement = useCallback(() => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const width = Math.max(rect.width, 210);
    const estHeight = (searchable ? 46 : 0) + Math.max(1, filteredOptions.length) * 34 + 10;
    setPlacement(computeDropdownPlacement(rect, width, 280, estHeight));
  }, [searchable, filteredOptions.length]);

  useLayoutEffect(() => {
    if (!open) {
      setPlacement(null);
      setQuery("");
      return;
    }
    updatePlacement();
    const raf = window.requestAnimationFrame(() => {
      if (searchable) {
        searchRef.current?.focus();
      }
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open, searchable, updatePlacement]);

  useEffect(() => {
    if (!open) return;
    const handleOutside = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        triggerRef.current &&
        !triggerRef.current.contains(target) &&
        (!menuRef.current || !menuRef.current.contains(target))
      ) {
        setOpen(false);
      }
    };
    const handleScroll = (e: Event) => {
      if (menuRef.current && menuRef.current.contains(e.target as Node)) return;
      updatePlacement();
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", handleOutside);
    window.addEventListener("scroll", handleScroll, true);
    window.addEventListener("resize", updatePlacement);
    window.addEventListener("keydown", handleKey);
    return () => {
      window.removeEventListener("mousedown", handleOutside);
      window.removeEventListener("scroll", handleScroll, true);
      window.removeEventListener("resize", updatePlacement);
      window.removeEventListener("keydown", handleKey);
    };
  }, [open, updatePlacement]);

  const selectedOpt = options.find((o) => o.value === value);
  const displayLabel = selectedOpt?.label || value || placeholder;
  const trimmedQuery = query.trim();
  const hasExactQueryMatch = options.some(
    (o) => o.label.toLowerCase() === trimmedQuery.toLowerCase()
  );

  return (
    <div className={`eq-dropdown-container ${className}`} ref={triggerRef}>
      <button
        type="button"
        className={`eq-dropdown-trigger ${!value ? "is-placeholder" : ""}`}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className="eq-dropdown-trigger-label">{displayLabel}</span>
        {selectedOpt?.badge && <span className="eq-dropdown-trigger-badge">{selectedOpt.badge}</span>}
        <span className="eq-dropdown-arrow">{open ? "▲" : "▼"}</span>
      </button>

      {open &&
        placement &&
        createPortal(
          <div
            ref={menuRef}
            className="eq-dropdown-menu"
            style={{
              left: `${placement.left}px`,
              width: `${placement.width}px`,
              maxHeight: `${placement.maxHeight}px`,
              ...(placement.openUpwards
                ? { bottom: `${placement.bottom}px` }
                : { top: `${placement.top}px` }),
            }}
            onClick={(e) => e.stopPropagation()}
          >
            {searchable && (
              <div className="eq-dropdown-search-wrap">
                <input
                  ref={searchRef}
                  type="text"
                  className="eq-dropdown-search-input"
                  placeholder={searchPlaceholder}
                  value={query}
                  onChange={(e) => setQuery(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" && allowCustomValue && trimmedQuery) {
                      e.preventDefault();
                      const exact = options.find(
                        (o) => o.label.toLowerCase() === trimmedQuery.toLowerCase()
                      );
                      onChange(exact ? exact.value : trimmedQuery);
                      setOpen(false);
                    }
                  }}
                />
                {allowCustomValue && trimmedQuery && !hasExactQueryMatch && (
                  <button
                    type="button"
                    className="eq-dropdown-custom-btn"
                    onClick={() => {
                      onChange(trimmedQuery);
                      setOpen(false);
                    }}
                  >
                    Выбрать
                  </button>
                )}
              </div>
            )}

            <div className="eq-dropdown-list">
              {filteredOptions.length === 0 ? (
                <div className="eq-dropdown-empty">
                  {allowCustomValue && trimmedQuery
                    ? `Нажмите Enter или «Выбрать», чтобы указать «${trimmedQuery}»`
                    : "Ничего не найдено"}
                </div>
              ) : (
                filteredOptions.map((opt) => (
                  <button
                    key={opt.value}
                    type="button"
                    className={`eq-dropdown-item ${opt.value === value ? "active" : ""}`}
                    onClick={() => {
                      onChange(opt.value);
                      setOpen(false);
                    }}
                  >
                    <span className="eq-dropdown-item-label">{opt.label}</span>
                    {opt.badge && <span className="eq-dropdown-item-badge">{opt.badge}</span>}
                  </button>
                ))
              )}
            </div>
          </div>,
          document.body
        )}
    </div>
  );
};

interface EqMultiGenreDropdownProps {
  selectedGenres: string[];
  placeholder: string;
  options: EqDropdownOption[];
  genrePresetOwners: Map<string, string>;
  targetPresetLabel?: string;
  onChange: (nextGenres: string[]) => void;
  className?: string;
}

const EqMultiGenreDropdown: React.FC<EqMultiGenreDropdownProps> = ({
  selectedGenres,
  placeholder,
  options,
  genrePresetOwners,
  targetPresetLabel,
  onChange,
  className = "",
}) => {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [placement, setPlacement] = useState<DropdownPlacement | null>(null);
  const triggerRef = useRef<HTMLDivElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const selectedLowerSet = useMemo(
    () => new Set(selectedGenres.map((g) => g.trim().toLowerCase())),
    [selectedGenres]
  );

  // Merge standard/library genres with any custom genres currently selected
  const mergedOptions = useMemo(() => {
    const map = new Map<string, EqDropdownOption>();
    for (const opt of options) {
      map.set(opt.value.toLowerCase(), opt);
    }
    for (const sel of selectedGenres) {
      const clean = sel.trim();
      if (clean && !map.has(clean.toLowerCase())) {
        map.set(clean.toLowerCase(), { value: clean, label: clean });
      }
    }
    return Array.from(map.values()).sort((a, b) =>
      a.label.localeCompare(b.label, "ru", { sensitivity: "base" })
    );
  }, [options, selectedGenres]);

  const filteredOptions = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return mergedOptions;
    return mergedOptions.filter((opt) => opt.label.toLowerCase().includes(q));
  }, [mergedOptions, query]);

  const updatePlacement = useCallback(() => {
    const el = triggerRef.current;
    if (!el) return;
    const rect = el.getBoundingClientRect();
    const width = Math.max(rect.width, 260);
    const estHeight = 46 + 34 + Math.max(1, filteredOptions.length) * 34 + 12;
    setPlacement(computeDropdownPlacement(rect, width, 320, estHeight));
  }, [filteredOptions.length]);

  useLayoutEffect(() => {
    if (!open) {
      setPlacement(null);
      setQuery("");
      return;
    }
    updatePlacement();
    const raf = window.requestAnimationFrame(() => {
      searchRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(raf);
  }, [open, updatePlacement]);

  useEffect(() => {
    if (!open) return;
    const handleOutside = (e: MouseEvent) => {
      const target = e.target as Node;
      if (
        triggerRef.current &&
        !triggerRef.current.contains(target) &&
        (!menuRef.current || !menuRef.current.contains(target))
      ) {
        setOpen(false);
      }
    };
    const handleScroll = (e: Event) => {
      if (menuRef.current && menuRef.current.contains(e.target as Node)) return;
      updatePlacement();
    };
    const handleKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", handleOutside);
    window.addEventListener("scroll", handleScroll, true);
    window.addEventListener("resize", updatePlacement);
    window.addEventListener("keydown", handleKey);
    return () => {
      window.removeEventListener("mousedown", handleOutside);
      window.removeEventListener("scroll", handleScroll, true);
      window.removeEventListener("resize", updatePlacement);
      window.removeEventListener("keydown", handleKey);
    };
  }, [open, updatePlacement]);

  const toggleGenre = (genreVal: string) => {
    const clean = genreVal.trim();
    if (!clean) return;
    const lower = clean.toLowerCase();
    if (selectedLowerSet.has(lower)) {
      onChange(selectedGenres.filter((g) => g.trim().toLowerCase() !== lower));
    } else {
      onChange([...selectedGenres, clean]);
    }
  };

  const addCustomGenre = (raw: string) => {
    const clean = raw.trim();
    if (!clean) return;
    const exact = mergedOptions.find((o) => o.label.toLowerCase() === clean.toLowerCase());
    const canonical = exact ? exact.value : clean;
    if (!selectedLowerSet.has(canonical.toLowerCase())) {
      onChange([...selectedGenres, canonical]);
    }
    setQuery("");
  };

  const selectAllFiltered = () => {
    const next = [...selectedGenres];
    const seen = new Set(selectedLowerSet);
    for (const opt of filteredOptions) {
      const lower = opt.value.toLowerCase();
      if (!seen.has(lower)) {
        seen.add(lower);
        next.push(opt.value);
      }
    }
    onChange(next);
  };

  const clearSelection = () => {
    onChange([]);
  };

  const trimmedQuery = query.trim();
  const hasExactQueryMatch = mergedOptions.some(
    (o) => o.label.toLowerCase() === trimmedQuery.toLowerCase()
  );

  let triggerSummary = placeholder;
  if (selectedGenres.length === 1) {
    triggerSummary = selectedGenres[0];
  } else if (selectedGenres.length > 1) {
    const preview = selectedGenres.slice(0, 2).join(", ");
    triggerSummary =
      selectedGenres.length > 2
        ? `${preview} (+ ещё ${selectedGenres.length - 2})`
        : preview;
  }

  return (
    <div className={`eq-dropdown-container ${className}`} ref={triggerRef}>
      <button
        type="button"
        className={`eq-dropdown-trigger ${selectedGenres.length === 0 ? "is-placeholder" : ""}`}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className="eq-dropdown-trigger-label">{triggerSummary}</span>
        {selectedGenres.length > 0 && (
          <span className="eq-dropdown-trigger-badge">{selectedGenres.length}</span>
        )}
        <span className="eq-dropdown-arrow">{open ? "▲" : "▼"}</span>
      </button>

      {open &&
        placement &&
        createPortal(
          <div
            ref={menuRef}
            className="eq-dropdown-menu"
            style={{
              left: `${placement.left}px`,
              width: `${placement.width}px`,
              maxHeight: `${placement.maxHeight}px`,
              ...(placement.openUpwards
                ? { bottom: `${placement.bottom}px` }
                : { top: `${placement.top}px` }),
            }}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="eq-dropdown-search-wrap">
              <input
                ref={searchRef}
                type="text"
                className="eq-dropdown-search-input"
                placeholder="Поиск или ввод жанра..."
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && trimmedQuery) {
                    e.preventDefault();
                    addCustomGenre(trimmedQuery);
                  }
                }}
              />
              {trimmedQuery && !hasExactQueryMatch && (
                <button
                  type="button"
                  className="eq-dropdown-custom-btn"
                  onClick={() => addCustomGenre(trimmedQuery)}
                >
                  + Добавить
                </button>
              )}
            </div>

            <div className="eq-dropdown-actions-row">
              <button
                type="button"
                className="eq-dropdown-mini-action"
                onClick={selectAllFiltered}
                disabled={filteredOptions.length === 0}
              >
                Выбрать все{trimmedQuery ? ` (${filteredOptions.length})` : ""}
              </button>
              <button
                type="button"
                className="eq-dropdown-mini-action"
                onClick={clearSelection}
                disabled={selectedGenres.length === 0}
              >
                Снять выбор
              </button>
            </div>

            <div className="eq-dropdown-list">
              {filteredOptions.length === 0 ? (
                <div className="eq-dropdown-empty">
                  {trimmedQuery
                    ? `Нажмите Enter или «+ Добавить», чтобы добавить жанр «${trimmedQuery}»`
                    : "Ничего не найдено"}
                </div>
              ) : (
                filteredOptions.map((opt) => {
                  const checked = selectedLowerSet.has(opt.value.toLowerCase());
                  const owner = genrePresetOwners.get(opt.value.toLowerCase());
                  const isSameTarget =
                    Boolean(owner && targetPresetLabel) &&
                    owner?.toLowerCase() === targetPresetLabel?.toLowerCase();
                  return (
                    <button
                      key={opt.value}
                      type="button"
                      className={`eq-dropdown-item eq-dropdown-check-item ${checked ? "active" : ""}`}
                      onClick={() => toggleGenre(opt.value)}
                    >
                      <span className={`eq-multi-check ${checked ? "checked" : ""}`} />
                      <span className="eq-dropdown-item-label">{opt.label}</span>
                      {owner && (
                        <span
                          className={`eq-dropdown-item-badge ${isSameTarget ? "is-same" : "is-other"}`}
                          title={
                            isSameTarget
                              ? `Уже связан с ${owner}`
                              : `Сейчас связан с ${owner}`
                          }
                        >
                          {isSameTarget ? "связан" : `→ ${owner}`}
                        </span>
                      )}
                    </button>
                  );
                })
              )}
            </div>
          </div>,
          document.body
        )}
    </div>
  );
};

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

function encodePresetRef(type: EqPresetRefType, name: string): string {
  return `${type}:${name}`;
}

function decodePresetRef(encoded: string): { presetType: EqPresetRefType; presetName: string } | null {
  if (encoded.startsWith("builtin:")) {
    return { presetType: "builtin", presetName: encoded.slice("builtin:".length) };
  }
  if (encoded.startsWith("custom:")) {
    return { presetType: "custom", presetName: encoded.slice("custom:".length) };
  }
  return null;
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
  const [modalTab, setModalTab] = useState<"eq" | "mappings">("eq");
  const [customPresets, setCustomPresets] = useState<CustomEqPreset[]>([]);
  const [activePreset, setActivePreset] = useState<EqActivePresetId>("builtin:Flat");
  const [defaultPreset, setDefaultPreset] = useState<EqActivePresetId>("builtin:Flat");
  const [defaultGains, setDefaultGains] = useState<number[]>([...EQ_PRESETS.Flat]);
  const [hasLoadedSettings, setHasLoadedSettings] = useState<boolean>(false);

  const [isSavingPreset, setIsSavingPreset] = useState<boolean>(false);
  const [newPresetName, setNewPresetName] = useState<string>("");
  const [saveError, setSaveError] = useState<string>("");
  const nameInputRef = useRef<HTMLInputElement>(null);

  // Genre -> Preset mappings state
  const [genreMappings, setGenreMappings] = useState<GenreEqMapping[]>([]);
  const [libraryGenres, setLibraryGenres] = useState<string[]>([]);
  const [newMappingGenres, setNewMappingGenres] = useState<string[]>([]);
  const [newMappingPresetRef, setNewMappingPresetRef] = useState<string>("builtin:Rock");
  const [mappingError, setMappingError] = useState<string>("");

  // Inline edit state for a grouped preset mapping card
  const [editingGroupKey, setEditingGroupKey] = useState<string | null>(null);
  const [editingGenres, setEditingGenres] = useState<string[]>([]);
  const [editingPresetRef, setEditingPresetRef] = useState<string>("");

  const gainsRef = useRef(gains);
  gainsRef.current = gains;
  const loadedSettingsGainsRef = useRef<number[] | null>(null);

  useEffect(() => {
    if (!isOpen) return;

    Promise.all([invokeGetAllSettings(), invokeGetAllGenres()])
      .then(([all, genresList]) => {
        const parsedCustom = parseCustomEqPresets(all[CUSTOM_PRESETS_SETTING_KEY]);
        const parsedMappings = parseGenreEqMappings(all[GENRE_MAPPINGS_SETTING_KEY]);

        let effectiveGains = gainsRef.current;
        if (all.eq_gains) {
          try {
            const parsedGains = JSON.parse(all.eq_gains);
            if (Array.isArray(parsedGains) && parsedGains.length === 10) {
              effectiveGains = parsedGains;
            }
          } catch {}
        }
        loadedSettingsGainsRef.current = effectiveGains;

        const initialActive = inferInitialActivePreset(
          effectiveGains,
          all[ACTIVE_PRESET_SETTING_KEY],
          parsedCustom
        );

        let initialDefaultGains = [...effectiveGains];
        if (all[DEFAULT_GAINS_SETTING_KEY]) {
          try {
            const parsedDefGains = JSON.parse(all[DEFAULT_GAINS_SETTING_KEY]);
            if (Array.isArray(parsedDefGains) && parsedDefGains.length === 10) {
              initialDefaultGains = parsedDefGains;
            }
          } catch {}
        }
        const initialDefault = all[DEFAULT_PRESET_SETTING_KEY]
          ? inferInitialActivePreset(
              initialDefaultGains,
              all[DEFAULT_PRESET_SETTING_KEY],
              parsedCustom
            )
          : initialActive;

        setCustomPresets(parsedCustom);
        setGenreMappings(parsedMappings);
        setActivePreset(initialActive);
        setDefaultPreset(initialDefault);
        setDefaultGains(initialDefaultGains);
        setHasLoadedSettings(true);

        if (!all[DEFAULT_PRESET_SETTING_KEY]) {
          void invokeSaveSetting(DEFAULT_PRESET_SETTING_KEY, initialDefault);
          void invokeSaveSetting(DEFAULT_GAINS_SETTING_KEY, JSON.stringify(initialDefaultGains));
        }

        if (Array.isArray(genresList)) {
          setLibraryGenres(genresList);
        }
      })
      .catch(() => {});

    let unlistenCustom: (() => void) | undefined;
    let unlistenActive: (() => void) | undefined;
    let unlistenDefault: (() => void) | undefined;
    let unlistenMappings: (() => void) | undefined;

    listen<{ presets: CustomEqPreset[] }>("equalizer-custom-presets-changed", (e) => {
      if (Array.isArray(e.payload?.presets)) {
        setCustomPresets(e.payload.presets);
      }
    }).then((fn) => {
      unlistenCustom = fn;
    });

    listen<{ activePreset: EqActivePresetId }>("equalizer-active-preset-changed", (e) => {
      if (e.payload?.activePreset) {
        setActivePreset(e.payload.activePreset);
      }
    }).then((fn) => {
      unlistenActive = fn;
    });

    listen<{ defaultPreset: EqActivePresetId; defaultGains?: number[] }>(
      "equalizer-default-preset-changed",
      (e) => {
        if (e.payload?.defaultPreset) {
          setDefaultPreset(e.payload.defaultPreset);
        }
        if (Array.isArray(e.payload?.defaultGains) && e.payload.defaultGains.length === 10) {
          setDefaultGains(e.payload.defaultGains);
        }
      }
    ).then((fn) => {
      unlistenDefault = fn;
    });

    listen<{ mappings: GenreEqMapping[] }>("equalizer-genre-mappings-changed", (e) => {
      if (Array.isArray(e.payload?.mappings)) {
        setGenreMappings(e.payload.mappings);
      }
    }).then((fn) => {
      unlistenMappings = fn;
    });

    return () => {
      if (unlistenCustom) unlistenCustom();
      if (unlistenActive) unlistenActive();
      if (unlistenDefault) unlistenDefault();
      if (unlistenMappings) unlistenMappings();
    };
  }, [isOpen]);

  // Ensure activePreset stays consistent with actual gains if gains arrive asynchronously
  // (e.g. initial load from StandaloneEqualizer or external Auto-EQ without matching preset state).
  const activePresetRef = useRef(activePreset);
  activePresetRef.current = activePreset;
  const customPresetsRef = useRef(customPresets);
  customPresetsRef.current = customPresets;
  const hasLoadedSettingsRef = useRef(hasLoadedSettings);
  hasLoadedSettingsRef.current = hasLoadedSettings;

  useEffect(() => {
    if (!hasLoadedSettingsRef.current) return;

    const loadedGains = loadedSettingsGainsRef.current;
    if (loadedGains) {
      if (gainsMatch(gains, loadedGains)) {
        loadedSettingsGainsRef.current = null;
      } else {
        // Wait until initial prop gains catch up with the settings loaded from SQLite
        return;
      }
    }

    const cur = activePresetRef.current;
    if (cur === "unsaved") return;

    if (cur.startsWith("builtin:")) {
      const name = cur.slice("builtin:".length);
      if (EQ_PRESETS[name] && gainsMatch(gains, EQ_PRESETS[name])) return;
    } else if (cur.startsWith("custom:")) {
      const name = cur.slice("custom:".length);
      const matched = customPresetsRef.current.find(
        (p) => p.name.toLowerCase() === name.toLowerCase()
      );
      if (matched && gainsMatch(gains, matched.gains)) return;
    }

    setActivePreset(inferInitialActivePreset(gains, undefined, customPresetsRef.current));
  }, [gains]);

  useEffect(() => {
    if (isSavingPreset) {
      nameInputRef.current?.focus();
    }
  }, [isSavingPreset]);

  const genreDropdownOptions = useMemo<EqDropdownOption[]>(() => {
    const map = new Map<string, string>();
    for (const g of libraryGenres) {
      const clean = g.trim();
      if (clean && !map.has(clean.toLowerCase())) {
        map.set(clean.toLowerCase(), clean);
      }
    }
    for (const g of STANDARD_EQ_GENRES) {
      if (!map.has(g.toLowerCase())) {
        map.set(g.toLowerCase(), g);
      }
    }
    return Array.from(map.values())
      .sort((a, b) => a.localeCompare(b, "ru", { sensitivity: "base" }))
      .map((g) => ({ value: g, label: g }));
  }, [libraryGenres]);

  const presetDropdownOptions = useMemo<EqDropdownOption[]>(() => {
    const builtins: EqDropdownOption[] = Object.keys(EQ_PRESETS).map((name) => ({
      value: encodePresetRef("builtin", name),
      label: name,
      badge: "Встроенный",
    }));
    const customs: EqDropdownOption[] = customPresets.map((p) => ({
      value: encodePresetRef("custom", p.name),
      label: p.name,
      badge: "Мой",
    }));
    return [...builtins, ...customs];
  }, [customPresets]);

  const defaultPresetDropdownOptions = useMemo<EqDropdownOption[]>(() => {
    const base = [...presetDropdownOptions];
    if (defaultPreset === "unsaved" || activePreset === "unsaved") {
      base.push({
        value: "unsaved",
        label: "Несохранённый (ручные ползунки)",
        badge: "Ручной",
      });
    }
    return base;
  }, [presetDropdownOptions, defaultPreset, activePreset]);

  // Keep selected preset in the add form valid if custom preset was deleted
  useEffect(() => {
    if (!presetDropdownOptions.some((o) => o.value === newMappingPresetRef)) {
      setNewMappingPresetRef(presetDropdownOptions[0]?.value || "builtin:Flat");
    }
  }, [presetDropdownOptions, newMappingPresetRef]);

  if (!isOpen) return null;

  const persistActivePreset = async (next: EqActivePresetId) => {
    setActivePreset(next);
    await invokeSaveSetting(ACTIVE_PRESET_SETTING_KEY, next);
    emit("equalizer-active-preset-changed", { activePreset: next }).catch(() => {});
  };

  const persistDefaultPreset = async (nextPreset: EqActivePresetId, nextGains: number[]) => {
    const normalized = normalizeEqGains(nextGains);
    setDefaultPreset(nextPreset);
    setDefaultGains(normalized);
    await invokeSaveSetting(DEFAULT_PRESET_SETTING_KEY, nextPreset);
    await invokeSaveSetting(DEFAULT_GAINS_SETTING_KEY, JSON.stringify(normalized));
    emit("equalizer-default-preset-changed", {
      defaultPreset: nextPreset,
      defaultGains: normalized,
    }).catch(() => {});
  };

  const persistCustomPresets = async (next: CustomEqPreset[]) => {
    setCustomPresets(next);
    await invokeSaveSetting(CUSTOM_PRESETS_SETTING_KEY, JSON.stringify(next));
    emit("equalizer-custom-presets-changed", { presets: next }).catch(() => {});
  };

  const persistGenreMappings = async (next: GenreEqMapping[]) => {
    setGenreMappings(next);
    await invokeSaveSetting(GENRE_MAPPINGS_SETTING_KEY, JSON.stringify(next));
    emit("equalizer-genre-mappings-changed", { mappings: next }).catch(() => {});
  };

  const handleSliderChange = (idx: number, val: number) => {
    const updated = [...gains];
    updated[idx] = val;
    onGainsChange(updated);
    if (activePreset !== "unsaved") {
      void persistActivePreset("unsaved");
    }
    void persistDefaultPreset("unsaved", updated);
  };

  const handleSelectBuiltinPreset = (presetName: string) => {
    if (!EQ_PRESETS[presetName]) return;
    const nextGains = [...EQ_PRESETS[presetName]];
    const presetId: EqActivePresetId = `builtin:${presetName}`;
    onGainsChange(nextGains);
    void persistActivePreset(presetId);
    void persistDefaultPreset(presetId, nextGains);
    setIsSavingPreset(false);
    setSaveError("");
  };

  const handleSelectCustomPreset = (preset: CustomEqPreset) => {
    const nextGains = [...preset.gains];
    const presetId: EqActivePresetId = `custom:${preset.name}`;
    onGainsChange(nextGains);
    void persistActivePreset(presetId);
    void persistDefaultPreset(presetId, nextGains);
    setIsSavingPreset(false);
    setSaveError("");
  };

  const validateNewPresetName = (rawName: string): string => {
    if (customPresets.length >= MAX_CUSTOM_EQ_PRESETS) {
      return `Достигнут лимит: максимум ${MAX_CUSTOM_EQ_PRESETS} пользовательских пресетов`;
    }
    const trimmed = rawName.trim();
    if (!trimmed) return "";
    const lower = trimmed.toLowerCase();
    if (lower === "несохраненный" || lower === "несохранённый" || lower === "custom") {
      return "Это имя зарезервировано";
    }
    const existsBuiltin = Object.keys(EQ_PRESETS).some((k) => k.toLowerCase() === lower);
    const existsCustom = customPresets.some((p) => p.name.toLowerCase() === lower);
    if (existsBuiltin || existsCustom) {
      return "Пресет с таким именем уже существует — укажите новое имя";
    }
    return "";
  };

  const handleSaveCustomPreset = async () => {
    const trimmed = newPresetName.trim();
    if (!trimmed) return;
    const err = validateNewPresetName(trimmed);
    if (err) {
      setSaveError(err);
      return;
    }

    const normalizedGains = normalizeEqGains(gains);
    const next = [...customPresets, { name: trimmed, gains: normalizedGains }];
    setNewPresetName("");
    setSaveError("");
    setIsSavingPreset(false);
    await persistCustomPresets(next);
    await persistActivePreset(`custom:${trimmed}`);
    await persistDefaultPreset(`custom:${trimmed}`, normalizedGains);
  };

  const handleDeleteCustomPreset = async (name: string, e: React.MouseEvent) => {
    e.stopPropagation();
    const deletedPreset = customPresets.find((p) => p.name === name);
    const next = customPresets.filter((p) => p.name !== name);
    await persistCustomPresets(next);
    if (activePreset === `custom:${name}`) {
      await persistActivePreset("unsaved");
    }
    if (defaultPreset.toLowerCase() === `custom:${name}`.toLowerCase()) {
      await persistDefaultPreset("unsaved", deletedPreset?.gains || defaultGains);
    }
  };

  const handleSelectDefaultPresetOption = async (val: string) => {
    if (val === "unsaved") {
      const targetGains = activePreset === "unsaved" ? gains : defaultGains;
      await persistDefaultPreset("unsaved", targetGains);
      return;
    }
    const resolved = resolveDefaultPresetState(val, defaultGains, customPresets);
    await persistDefaultPreset(resolved.activePreset, resolved.gains);
  };

  const handleReset = () => {
    handleSelectBuiltinPreset("Flat");
  };

  // Map each mapped genre (lowercase) -> owning preset name for badge hints in multi-select
  const genrePresetOwners = useMemo(() => {
    const map = new Map<string, string>();
    for (const m of genreMappings) {
      map.set(m.genre.trim().toLowerCase(), m.presetName);
    }
    return map;
  }, [genreMappings]);

  const presetGroups = useMemo(
    () => groupMappingsByPreset(genreMappings),
    [genreMappings]
  );

  // Genre Mapping Handlers (many genres -> one preset; reassigns cleanly if a genre belonged elsewhere)
  const handleAddMapping = async () => {
    const cleanedGenres: string[] = [];
    const seen = new Set<string>();
    for (const raw of newMappingGenres) {
      const clean = raw.trim();
      const lower = clean.toLowerCase();
      if (clean && !seen.has(lower)) {
        seen.add(lower);
        cleanedGenres.push(clean);
      }
    }

    if (cleanedGenres.length === 0) {
      setMappingError("Выберите хотя бы один жанр");
      return;
    }
    const decoded = decodePresetRef(newMappingPresetRef);
    if (!decoded) {
      setMappingError("Выберите пресет эквалайзера");
      return;
    }

    const filteredExisting = genreMappings.filter(
      (m) => !seen.has(m.genre.trim().toLowerCase())
    );
    const additions: GenreEqMapping[] = cleanedGenres.map((genre) => ({
      genre,
      presetType: decoded.presetType,
      presetName: decoded.presetName,
    }));
    const next = [...filteredExisting, ...additions];

    setNewMappingGenres([]);
    setMappingError("");
    await persistGenreMappings(next);
    if (!isAutoGenre) {
      onToggleAutoGenre(true);
    }
  };

  const startEditGroup = (group: PresetGenreGroup) => {
    setEditingGroupKey(group.key);
    setEditingGenres([...group.genres]);
    setEditingPresetRef(encodePresetRef(group.presetType, group.presetName));
    setMappingError("");
  };

  const cancelEditGroup = () => {
    setEditingGroupKey(null);
    setEditingGenres([]);
    setEditingPresetRef("");
    setMappingError("");
  };

  const saveEditGroup = async () => {
    if (!editingGroupKey) return;
    const cleanedGenres: string[] = [];
    const seen = new Set<string>();
    for (const raw of editingGenres) {
      const clean = raw.trim();
      const lower = clean.toLowerCase();
      if (clean && !seen.has(lower)) {
        seen.add(lower);
        cleanedGenres.push(clean);
      }
    }
    if (cleanedGenres.length === 0) {
      setMappingError("Выберите хотя бы один жанр или удалите связь");
      return;
    }
    const decoded = decodePresetRef(editingPresetRef);
    if (!decoded) {
      setMappingError("Выберите пресет эквалайзера");
      return;
    }

    // Remove all entries of the edited group AND any genres we're reassigning into it
    const remaining = genreMappings.filter((m) => {
      const itemGroupKey = getPresetGroupKey(m.presetType, m.presetName);
      if (itemGroupKey === editingGroupKey) return false;
      if (seen.has(m.genre.trim().toLowerCase())) return false;
      return true;
    });
    const updatedGroupEntries: GenreEqMapping[] = cleanedGenres.map((genre) => ({
      genre,
      presetType: decoded.presetType,
      presetName: decoded.presetName,
    }));
    const next = [...remaining, ...updatedGroupEntries];

    setEditingGroupKey(null);
    setEditingGenres([]);
    setEditingPresetRef("");
    setMappingError("");
    await persistGenreMappings(next);
    if (!isAutoGenre) {
      onToggleAutoGenre(true);
    }
  };

  const handleDeleteSingleGenre = async (genreName: string) => {
    const targetLower = genreName.trim().toLowerCase();
    const next = genreMappings.filter((m) => m.genre.trim().toLowerCase() !== targetLower);
    setMappingError("");
    await persistGenreMappings(next);
  };

  const handleDeletePresetGroup = async (groupKey: string) => {
    const next = genreMappings.filter(
      (m) => getPresetGroupKey(m.presetType, m.presetName) !== groupKey
    );
    if (editingGroupKey === groupKey) {
      setEditingGroupKey(null);
    }
    setMappingError("");
    await persistGenreMappings(next);
  };

  const isCustomLimitReached = customPresets.length >= MAX_CUSTOM_EQ_PRESETS;
  const activeBuiltinName = activePreset.startsWith("builtin:")
    ? activePreset.slice("builtin:".length)
    : null;
  const activeCustomName = activePreset.startsWith("custom:")
    ? activePreset.slice("custom:".length)
    : null;
  const liveSaveError = isSavingPreset ? validateNewPresetName(newPresetName) || saveError : "";

  const isGroupPresetMissing = (g: { presetType: EqPresetRefType; presetName: string }) => {
    if (g.presetType === "builtin") return !EQ_PRESETS[g.presetName];
    return !customPresets.some((p) => p.name.toLowerCase() === g.presetName.toLowerCase());
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="eq-modal" onClick={(e) => e.stopPropagation()}>
        {/* Title Bar matching Folder Browser / Library */}
        <div className="eq-modal-titlebar" data-tauri-drag-region>
          <div className="eq-title-left" data-tauri-drag-region>
            <FlameIcon size={16} color="var(--accent-color, #fbbf24)" />
            <span className="eq-title-text">10-Полосный Эквалайзер</span>
          </div>

          <div className="eq-titlebar-tabs" data-tauri-drag-region="false">
            <button
              type="button"
              className={`eq-titlebar-tab ${modalTab === "eq" ? "active" : ""}`}
              onClick={() => setModalTab("eq")}
            >
              Эквалайзер
            </button>
            <button
              type="button"
              className={`eq-titlebar-tab ${modalTab === "mappings" ? "active" : ""}`}
              onClick={() => setModalTab("mappings")}
            >
              Связи жанров{genreMappings.length > 0 ? ` (${genreMappings.length})` : ""}
            </button>
          </div>

          <button className="eq-close-btn" onClick={onClose} title="Закрыть" aria-label="Закрыть">
            <WindowCloseIcon size={12} />
          </button>
        </div>

        <div className="eq-modal-content">
          {modalTab === "eq" ? (
            <>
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
                      type="button"
                      className={`eq-preset-pill ${activeBuiltinName === preset ? "active" : ""}`}
                      onClick={() => handleSelectBuiltinPreset(preset)}
                    >
                      {preset}
                    </button>
                  ))}
                </div>
                <button className="eq-reset-btn" onClick={handleReset} title="Сбросить все полосы в 0 dB (Flat)">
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
              <div className="eq-custom-section">
                <div className="eq-presets-bar eq-custom-presets-bar">
                  <span className="eq-preset-lbl">
                    Мои пресеты ({customPresets.length}/{MAX_CUSTOM_EQ_PRESETS}):
                  </span>
                  {isSavingPreset ? (
                    <div className="eq-save-preset-form">
                      <input
                        ref={nameInputRef}
                        type="text"
                        className="eq-preset-input"
                        placeholder="Новое название пресета..."
                        value={newPresetName}
                        maxLength={32}
                        onChange={(e) => {
                          setNewPresetName(e.target.value);
                          setSaveError("");
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") handleSaveCustomPreset();
                          else if (e.key === "Escape") {
                            setIsSavingPreset(false);
                            setNewPresetName("");
                            setSaveError("");
                          }
                        }}
                      />
                      <button
                        type="button"
                        className="eq-preset-pill eq-custom-save-confirm"
                        onClick={handleSaveCustomPreset}
                        disabled={!newPresetName.trim() || Boolean(liveSaveError)}
                      >
                        Сохранить
                      </button>
                      <button
                        type="button"
                        className="eq-reset-btn"
                        onClick={() => {
                          setIsSavingPreset(false);
                          setNewPresetName("");
                          setSaveError("");
                        }}
                      >
                        Отмена
                      </button>
                    </div>
                  ) : (
                    <>
                      <div className="eq-presets-scroll">
                        {hasLoadedSettings && activePreset === "unsaved" && (
                          <span
                            className="eq-preset-pill eq-unsaved-pill active"
                            title="Несохранённая настройка ползунков — сохраните под новым именем или выберите другой пресет"
                          >
                            Несохранённый
                          </span>
                        )}
                        {customPresets.length === 0 && activePreset !== "unsaved" ? (
                          <span className="eq-presets-empty">Нет сохранённых</span>
                        ) : (
                          customPresets.map((preset) => (
                            <div
                              key={preset.name}
                              className={`eq-preset-pill eq-custom-pill ${
                                activeCustomName?.toLowerCase() === preset.name.toLowerCase() ? "active" : ""
                              }`}
                              onClick={() => handleSelectCustomPreset(preset)}
                              role="button"
                              tabIndex={0}
                              title={`Применить пресет «${preset.name}»`}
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
                        onClick={() => {
                          setSaveError("");
                          setIsSavingPreset(true);
                        }}
                        disabled={isCustomLimitReached}
                        title={
                          isCustomLimitReached
                            ? `Достигнут лимит (${MAX_CUSTOM_EQ_PRESETS} пресетов). Удалите один из существующих.`
                            : "Сохранить текущие настройки эквалайзера под новым именем"
                        }
                      >
                        + Сохранить
                      </button>
                    </>
                  )}
                </div>
                {liveSaveError && <div className="eq-inline-error">{liveSaveError}</div>}
              </div>
            </>
          ) : (
            <div className="eq-mappings-pane">
              <div className="eq-mappings-header-note">
                <span>
                  Связи проверяются по <strong>первому жанру</strong> трека. К одному пресету можно привязать сразу несколько жанров.
                </span>
                <label className="eq-toggle-label eq-mappings-auto-toggle">
                  <input
                    type="checkbox"
                    checked={isAutoGenre}
                    onChange={(e) => onToggleAutoGenre(e.target.checked)}
                    className="eq-checkbox"
                  />
                  <span className="eq-toggle-text">Авто-EQ</span>
                </label>
              </div>

              {!isAutoGenre && genreMappings.length > 0 && (
                <div className="eq-mappings-disabled-banner">
                  <span>
                    Режим «Авто-EQ по жанру» сейчас выключен — сохранённые связи не будут применяться при смене трека.
                  </span>
                  <button
                    type="button"
                    className="eq-mappings-enable-btn"
                    onClick={() => onToggleAutoGenre(true)}
                  >
                    Включить Авто-EQ
                  </button>
                </div>
              )}

              {/* Default Preset Row (used for tracks with unmapped primary genre) */}
              <div className="eq-default-preset-card">
                <div className="eq-default-preset-info">
                  <span className="eq-mapping-field-lbl">Пресет по умолчанию</span>
                  <span className="eq-default-preset-hint">
                    Возвращается для треков без связи (также запоминается при выборе пресета вручную)
                  </span>
                </div>
                <div className="eq-default-preset-select">
                  <EqSelectDropdown
                    value={defaultPreset}
                    placeholder="Flat"
                    options={defaultPresetDropdownOptions}
                    onChange={(val) => void handleSelectDefaultPresetOption(val)}
                    searchable={defaultPresetDropdownOptions.length > 10}
                    searchPlaceholder="Поиск пресета..."
                  />
                </div>
              </div>

              {/* Add Mapping Card: 1 Preset -> Many Genres */}
              <div className="eq-mapping-add-card">
                <div className="eq-mapping-add-field eq-mapping-preset-field">
                  <span className="eq-mapping-field-lbl">Пресет эквалайзера</span>
                  <EqSelectDropdown
                    value={newMappingPresetRef}
                    placeholder="Выберите пресет..."
                    options={presetDropdownOptions}
                    onChange={(val) => {
                      setNewMappingPresetRef(val);
                      setMappingError("");
                    }}
                    searchable={presetDropdownOptions.length > 10}
                    searchPlaceholder="Поиск пресета..."
                  />
                </div>

                <div className="eq-mapping-add-field">
                  <span className="eq-mapping-field-lbl">Жанры (можно несколько)</span>
                  <EqMultiGenreDropdown
                    selectedGenres={newMappingGenres}
                    placeholder="Выберите один или несколько жанров..."
                    options={genreDropdownOptions}
                    genrePresetOwners={genrePresetOwners}
                    targetPresetLabel={decodePresetRef(newMappingPresetRef)?.presetName}
                    onChange={(nextGenres) => {
                      setNewMappingGenres(nextGenres);
                      setMappingError("");
                    }}
                  />
                </div>

                <button
                  type="button"
                  className="eq-mapping-add-btn"
                  onClick={handleAddMapping}
                  disabled={newMappingGenres.length === 0 || !newMappingPresetRef}
                >
                  {newMappingGenres.length > 1
                    ? `Связать (${newMappingGenres.length})`
                    : "Связать"}
                </button>
              </div>

              {mappingError && <div className="eq-inline-error">{mappingError}</div>}

              {/* Existing Mappings Grouped by Preset */}
              <div className="eq-mappings-list-wrap">
                {presetGroups.length === 0 ? (
                  <div className="eq-mappings-empty">
                    Пользовательских связей пока нет. Выберите пресет и один или несколько жанров выше.
                  </div>
                ) : (
                  <div className="eq-mappings-list">
                    {presetGroups.map((group) => {
                      const isEditing = editingGroupKey === group.key;
                      const missing = isGroupPresetMissing(group);

                      if (isEditing) {
                        return (
                          <div key={group.key} className="eq-mapping-row editing">
                            <div className="eq-mapping-edit-controls">
                              <EqSelectDropdown
                                value={editingPresetRef}
                                placeholder="Пресет..."
                                options={presetDropdownOptions}
                                onChange={(val) => {
                                  setEditingPresetRef(val);
                                  setMappingError("");
                                }}
                                searchable={presetDropdownOptions.length > 10}
                                searchPlaceholder="Поиск пресета..."
                              />
                              <span className="eq-mapping-arrow">←</span>
                              <EqMultiGenreDropdown
                                selectedGenres={editingGenres}
                                placeholder="Выберите жанры..."
                                options={genreDropdownOptions}
                                genrePresetOwners={genrePresetOwners}
                                targetPresetLabel={decodePresetRef(editingPresetRef)?.presetName}
                                onChange={(nextGenres) => {
                                  setEditingGenres(nextGenres);
                                  setMappingError("");
                                }}
                              />
                            </div>
                            <div className="eq-mapping-row-actions">
                              <button
                                type="button"
                                className="eq-mapping-save-btn"
                                onClick={saveEditGroup}
                              >
                                Сохранить
                              </button>
                              <button
                                type="button"
                                className="eq-reset-btn"
                                onClick={cancelEditGroup}
                              >
                                Отмена
                              </button>
                            </div>
                          </div>
                        );
                      }

                      return (
                        <div key={group.key} className="eq-mapping-group-card">
                          <div className="eq-mapping-group-head">
                            <div className="eq-mapping-info">
                              <span className={`eq-mapping-preset-name ${missing ? "missing" : ""}`}>
                                {group.presetName}
                              </span>
                              <span className={`eq-mapping-type-badge ${missing ? "missing" : ""}`}>
                                {missing
                                  ? "Пресет удалён"
                                  : group.presetType === "custom"
                                  ? "Мой"
                                  : "Встроенный"}
                              </span>
                              <span className="eq-mapping-count-badge">
                                {group.genres.length}
                              </span>
                            </div>
                            <div className="eq-mapping-row-actions">
                              <button
                                type="button"
                                className="eq-mapping-edit-btn"
                                onClick={() => startEditGroup(group)}
                                title={`Изменить связи для пресета «${group.presetName}»`}
                              >
                                Изменить
                              </button>
                              <button
                                type="button"
                                className="eq-mapping-del-btn"
                                onClick={() => handleDeletePresetGroup(group.key)}
                                title={`Удалить все связи пресета «${group.presetName}»`}
                                aria-label={`Удалить все связи пресета «${group.presetName}»`}
                              >
                                ×
                              </button>
                            </div>
                          </div>
                          <div className="eq-mapping-genres-wrap">
                            {group.genres.map((genreName) => (
                              <span key={genreName} className="eq-mapping-genre-chip">
                                <span className="eq-mapping-genre-chip-label">{genreName}</span>
                                <button
                                  type="button"
                                  className="eq-mapping-chip-del"
                                  onClick={() => handleDeleteSingleGenre(genreName)}
                                  title={`Убрать жанр «${genreName}»`}
                                  aria-label={`Убрать жанр «${genreName}»`}
                                >
                                  ×
                                </button>
                              </span>
                            ))}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
