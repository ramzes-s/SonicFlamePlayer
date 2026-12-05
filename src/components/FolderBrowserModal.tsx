import React, { useState, useEffect, useMemo, useRef } from "react";
import { WindowCloseIcon, FolderIcon } from "../assets/icons";
import {
  invokeGetLibraryFolders,
  invokeGetLibraryFolder,
  invokeGetAllSettings,
  LibraryFolderDto,
} from "../utils/audioBridge";
import "./FolderBrowserModal.css";

interface FolderBrowserModalProps {
  isOpen: boolean;
  onClose: () => void;
  onSelectFolder: (folderPath: string, folderName: string) => void | Promise<void>;
  initialFolderPath?: string;
  title?: string;
  confirmButtonText?: string;
  showCancelButton?: boolean;
}

interface TreeNode {
  path: string;
  name: string;
  trackCount: number;
  children: TreeNode[];
}

const norm = (p?: string | null) => (p || "").replace(/[/\\]+/g, "/").replace(/\/+$/, "").toLowerCase();

const collator = new Intl.Collator("en", { numeric: true, sensitivity: "base" });
function naturalCompare(a: string, b: string): number {
  const res = collator.compare(a, b);
  if (res !== 0) return res;
  return a.localeCompare(b);
}

export const FolderBrowserModal: React.FC<FolderBrowserModalProps> = ({
  isOpen,
  onClose,
  onSelectFolder,
  initialFolderPath,
  title = "Выберите папку с музыкой",
  confirmButtonText = "Выбрать",
  showCancelButton = true,
}) => {
  const [rootFolder, setRootFolder] = useState<string>("");
  const [folders, setFolders] = useState<LibraryFolderDto[]>([]);
  const [selectedPath, setSelectedPath] = useState<string>("");
  const [searchQuery, setSearchQuery] = useState<string>("");
  const [sortMode, setSortMode] = useState<"name_asc" | "name_desc" | "tracks">("name_asc");
  const [expandedPaths, setExpandedPaths] = useState<Set<string>>(new Set());
  const [favoriteFolders, setFavoriteFolders] = useState<string[]>(() => {
    try {
      const saved = localStorage.getItem("sf_favorite_folders");
      const parsed = saved ? JSON.parse(saved) : [];
      return Array.isArray(parsed)
        ? parsed.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
        : [];
    } catch {
      return [];
    }
  });

  // Load folders from SQLite database and auto-focus currently active folder
  useEffect(() => {
    if (!isOpen) return;

    (async () => {
      const root = await invokeGetLibraryFolder();
      if (root) {
        setRootFolder(root);
      }
      const list = await invokeGetLibraryFolders();
      setFolders(list);

      // Determine initial folder to select & focus
      let targetFolder = initialFolderPath?.trim();
      if (!targetFolder) {
        try {
          const all = await invokeGetAllSettings();
          if (all.session_state) {
            const sess = JSON.parse(all.session_state);
            if (sess.active_track_filepath) {
              targetFolder = sess.active_track_filepath.split(/[/\\]/).slice(0, -1).join("\\");
            }
          }
          if (!targetFolder && all.active_playlist_kind?.startsWith("folder:")) {
            targetFolder = all.active_playlist_kind.replace("folder:", "");
          }
        } catch (e) {
          console.warn("FolderBrowser auto-focus error:", e);
        }
      }

      if (targetFolder) {
        const targetNorm = norm(targetFolder);
        const matched = list.find((f) => norm(f.path) === targetNorm);
        const activePath = matched ? matched.path : targetFolder;
        setSelectedPath(activePath);

        // Auto-expand all parent folders leading to this folder
        const toExpand = new Set<string>();
        let currNorm = norm(activePath);
        while (currNorm && currNorm !== norm(root)) {
          const item = list.find((f) => norm(f.path) === currNorm);
          if (!item || !item.parent_path) break;
          toExpand.add(item.parent_path);
          currNorm = norm(item.parent_path);
        }
        if (toExpand.size > 0) {
          setExpandedPaths((prev) => new Set([...prev, ...toExpand]));
        }
      } else if (root) {
        setSelectedPath(root);
      }
    })();
  }, [isOpen, initialFolderPath]);

  // Save favorite folders to localStorage
  const saveFavorites = (favs: string[]) => {
    setFavoriteFolders(favs);
    try {
      localStorage.setItem("sf_favorite_folders", JSON.stringify(favs));
    } catch (e) {
      console.warn("Save favorites error:", e);
    }
  };

  const handleAddFavorite = (pathOrName: string) => {
    const name = pathOrName.split(/[/\\]/).filter(Boolean).pop() || pathOrName;
    if (!favoriteFolders.includes(name)) {
      saveFavorites([...favoriteFolders, name]);
    }
  };

  const handleRemoveFavorite = (name: string, e: React.MouseEvent) => {
    e.stopPropagation();
    saveFavorites(favoriteFolders.filter((f) => f !== name));
  };

  // Total tracks across entire library
  const totalLibraryTracks = useMemo(() => {
    const rootNorm = norm(rootFolder);
    const rootItem = folders.find((f) => norm(f.path) === rootNorm);
    if (rootItem) return rootItem.track_count;
    return folders.reduce((sum, f) => Math.max(sum, f.track_count), 0);
  }, [folders, rootFolder]);

  // Key folders: top 10 direct first-level folders by track count
  const keyFolders = useMemo(() => {
    if (!rootFolder || folders.length === 0) return [];
    const rootClean = norm(rootFolder);
    const directSubs = folders.filter((f) => {
      const pClean = norm(f.parent_path);
      const fClean = norm(f.path);
      return pClean === rootClean && fClean !== rootClean;
    });

    directSubs.sort((a, b) => b.track_count - a.track_count);
    return directSubs.slice(0, 10);
  }, [folders, rootFolder]);

  // Build tree from flat folder list
  const treeNodes = useMemo(() => {
    if (!rootFolder || folders.length === 0) return [];
    const rootClean = norm(rootFolder);

    // Group children by parent path
    const childrenMap = new Map<string, LibraryFolderDto[]>();
    for (const f of folders) {
      if (norm(f.path) === rootClean) continue;
      const pr = norm(f.parent_path);
      if (!childrenMap.has(pr)) childrenMap.set(pr, []);
      childrenMap.get(pr)!.push(f);
    }

    function buildBranch(parentP: string): TreeNode[] {
      const list = childrenMap.get(parentP) || [];
      return list.map((item) => {
        const itemClean = norm(item.path);
        return {
          path: item.path,
          name: item.name,
          trackCount: item.track_count,
          children: buildBranch(itemClean),
        };
      });
    }

    const topNodes = buildBranch(rootClean);

    // Sorting helper using natural alphanumeric sort (Numbers -> Latin -> Cyrillic)
    function sortBranch(nodes: TreeNode[]): TreeNode[] {
      const sorted = [...nodes].sort((a, b) => {
        if (sortMode === "name_desc") {
          return -naturalCompare(a.name, b.name);
        }
        if (sortMode === "tracks") {
          const diff = b.trackCount - a.trackCount;
          if (diff !== 0) return diff;
          return naturalCompare(a.name, b.name);
        }
        return naturalCompare(a.name, b.name);
      });
      return sorted.map((n) => ({ ...n, children: sortBranch(n.children) }));
    }

    return sortBranch(topNodes);
  }, [folders, rootFolder, sortMode]);

  // Filter tree nodes if search query is entered
  const filteredTreeNodes = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return treeNodes;

    function filterBranch(nodes: TreeNode[]): TreeNode[] {
      const matches: TreeNode[] = [];
      for (const node of nodes) {
        const childMatches = filterBranch(node.children);
        const selfMatch = node.name.toLowerCase().includes(q);
        if (selfMatch || childMatches.length > 0) {
          matches.push({
            ...node,
            children: selfMatch && childMatches.length === 0 ? node.children : childMatches,
          });
        }
      }
      return matches;
    }

    return filterBranch(treeNodes);
  }, [treeNodes, searchQuery]);

  // Selected folder track count
  const selectedTrackCount = useMemo(() => {
    if (!selectedPath) return 0;
    if (norm(selectedPath) === norm(rootFolder)) {
      return totalLibraryTracks;
    }
    const found = folders.find((f) => norm(f.path) === norm(selectedPath));
    return found ? found.track_count : 0;
  }, [selectedPath, rootFolder, folders, totalLibraryTracks]);

  // Show only favorite folders that actually exist in the current library
  const visibleFavorites = useMemo(() => {
    if (folders.length === 0) return [];
    return favoriteFolders.filter((favName) =>
      folders.some(
        (f) =>
          norm(f.name) === norm(favName) ||
          norm(f.path).endsWith("/" + norm(favName)) ||
          norm(f.path) === norm(favName)
      )
    );
  }, [favoriteFolders, folders]);

  if (!isOpen) return null;

  const toggleExpand = (p: string, e: React.MouseEvent) => {
    e.stopPropagation();
    setExpandedPaths((prev) => {
      const next = new Set(prev);
      if (next.has(p)) next.delete(p);
      else next.add(p);
      return next;
    });
  };

  const handleSelectAndClose = async (path: string, name?: string) => {
    if (!path) return;
    const isRoot = norm(path) === norm(rootFolder);
    const folderName = name || (isRoot
      ? "Вся музыка"
      : path.split(/[/\\]/).filter(Boolean).pop() || path);

    try {
      await onSelectFolder(path, folderName);
    } catch (e) {
      console.warn("onSelectFolder error:", e);
    }
    onClose();
  };

  const handleConfirmSelect = async () => {
    if (!selectedPath) return;
    await handleSelectAndClose(selectedPath);
  };

  return (
    <div className="folder-nav-overlay" onClick={onClose}>
      <div className="folder-nav-dialog" onClick={(e) => e.stopPropagation()}>
        {/* Title Bar */}
        <div className="folder-nav-titlebar" data-tauri-drag-region>
          <div className="folder-nav-title-left" data-tauri-drag-region>
            <div className="folder-nav-logo-icon">🔥</div>
            <span className="folder-nav-title-text">{title}</span>
          </div>
          <button className="folder-nav-close-btn" onClick={onClose} aria-label="Закрыть">
            <WindowCloseIcon size={14} />
          </button>
        </div>

        {/* Body: Left Sidebar + Right Folder Tree */}
        <div className="folder-nav-body">
          {/* Left Column: Key Folders & Favorites */}
          <aside className="folder-nav-sidebar">
            <div className="folder-sidebar-section">
              <span className="folder-sidebar-header">Ключевые папки</span>

              {/* All Music (Root) */}
              <div
                className={`folder-key-item ${norm(selectedPath) === norm(rootFolder) ? "active" : ""}`}
                onClick={() => setSelectedPath(rootFolder)}
                onDoubleClick={async () => {
                  setSelectedPath(rootFolder);
                  await handleSelectAndClose(rootFolder, "Вся музыка");
                }}
              >
                <div className="folder-key-name-col">
                  <FolderIcon size={16} color="var(--accent-color, #fbbf24)" />
                  <span className="folder-key-name">Вся музыка</span>
                </div>
                <span className="folder-key-count">{totalLibraryTracks.toLocaleString()}</span>
              </div>

              {/* Top 10 Direct Folders with Most Tracks */}
              <div className="folder-key-list">
                {keyFolders.map((kf) => (
                  <div
                    key={kf.path}
                    className={`folder-key-item ${norm(selectedPath) === norm(kf.path) ? "active" : ""}`}
                    onClick={() => setSelectedPath(kf.path)}
                    onDoubleClick={async () => {
                      setSelectedPath(kf.path);
                      await handleSelectAndClose(kf.path, kf.name);
                    }}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      handleAddFavorite(kf.name);
                    }}
                  >
                    <div className="folder-key-name-col">
                      <FolderIcon size={15} color="#9ca3af" />
                      <span className="folder-key-name" title={kf.name}>{kf.name}</span>
                    </div>
                    <span className="folder-key-count">{kf.track_count.toLocaleString()}</span>
                  </div>
                ))}
              </div>
            </div>

            {/* Favorite Folders */}
            <div className="folder-sidebar-section favorites">
              <span className="folder-sidebar-header fav-header">Избранные папки</span>
              <div className="folder-fav-list">
                {visibleFavorites.length === 0 ? (
                  <div style={{ fontSize: 11.5, color: "#6b7280", padding: "6px 8px", lineHeight: 1.35 }}>
                    ПКМ по папке, чтобы добавить
                  </div>
                ) : (
                  visibleFavorites.map((favName) => (
                    <div
                      key={favName}
                      className={`folder-fav-item ${selectedPath.toLowerCase().endsWith(favName.toLowerCase()) ? "active" : ""}`}
                      onClick={() => {
                        const matched = folders.find(
                          (f) => norm(f.name) === norm(favName) || norm(f.path).endsWith("/" + norm(favName)) || norm(f.path) === norm(favName)
                        );
                        if (matched) setSelectedPath(matched.path);
                      }}
                      onDoubleClick={async () => {
                        const matched = folders.find(
                          (f) => norm(f.name) === norm(favName) || norm(f.path).endsWith("/" + norm(favName)) || norm(f.path) === norm(favName)
                        );
                        if (matched) {
                          setSelectedPath(matched.path);
                          await handleSelectAndClose(matched.path, matched.name);
                        }
                      }}
                    >
                      <div className="folder-key-name-col">
                        <FolderIcon size={15} color="#d1d5db" />
                        <span className="folder-fav-name">{favName}</span>
                      </div>
                      <button
                        className="folder-fav-remove-btn"
                        onClick={(e) => handleRemoveFavorite(favName, e)}
                        title="Удалить из избранных"
                      >
                        ✕
                      </button>
                    </div>
                  ))
                )}
              </div>
            </div>
          </aside>

          {/* Right Column: Search + Tree View */}
          <main className="folder-nav-content">
            {/* Search and Sort Toolbar */}
            <div className="folder-tree-toolbar">
              <div className="folder-search-input-wrapper">
                <span className="folder-search-icon">🔍</span>
                <input
                  type="text"
                  placeholder="Быстрый поиск..."
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  className="folder-search-input"
                />
                {searchQuery && (
                  <button
                    className="folder-search-clear-btn"
                    onClick={() => setSearchQuery("")}
                    title="Очистить поиск"
                  >
                    ✕
                  </button>
                )}
              </div>

              <select
                value={sortMode}
                onChange={(e) => setSortMode(e.target.value as any)}
                className="folder-sort-select"
              >
                <option value="name_asc">По названию (A-Z / А-Я)</option>
                <option value="name_desc">По названию (Я-А / Z-A)</option>
                <option value="tracks">По трекам</option>
              </select>
            </div>

            {/* Tree View Scroll Area */}
            <div className="folder-tree-scroll-area">
              {filteredTreeNodes.length === 0 && (
                <div className="folder-tree-empty">
                  {folders.length === 0 ? "Папки еще не проиндексированы..." : "Ничего не найдено"}
                </div>
              )}
              {filteredTreeNodes.map((node) => (
                <TreeNodeItem
                  key={node.path}
                  node={node}
                  depth={0}
                  selectedPath={selectedPath}
                  expandedPaths={expandedPaths}
                  onSelect={(p) => setSelectedPath(p)}
                  onToggleExpand={toggleExpand}
                  onAddFavorite={handleAddFavorite}
                  onDoubleClickRow={handleSelectAndClose}
                  isSearching={searchQuery.trim().length > 0}
                />
              ))}
            </div>
          </main>
        </div>

        {/* Bottom Bar: Path, Track Count & Action Button */}
        <div className="folder-nav-bottom-bar">
          <div className="folder-bottom-info">
            <span className="folder-bottom-path" title={selectedPath}>
              {selectedPath || rootFolder || "Папка не выбрана"}
            </span>
            <span className="folder-bottom-count">
              {selectedTrackCount.toLocaleString()} {declOfNum(selectedTrackCount, ["трек", "трека", "треков"])}
            </span>
          </div>

          <div className="folder-bottom-actions">
            {showCancelButton && (
              <button
                type="button"
                className="folder-bottom-cancel-btn"
                onClick={onClose}
              >
                Отмена
              </button>
            )}
            <button
              type="button"
              className="folder-bottom-select-btn"
              onClick={handleConfirmSelect}
              disabled={!selectedPath}
            >
              {confirmButtonText}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};

interface TreeNodeItemProps {
  node: TreeNode;
  depth: number;
  selectedPath: string;
  expandedPaths: Set<string>;
  onSelect: (path: string) => void;
  onToggleExpand: (path: string, e: React.MouseEvent) => void;
  onAddFavorite: (name: string) => void;
  onDoubleClickRow: (path: string, name: string) => void | Promise<void>;
  isSearching?: boolean;
}

const TreeNodeItem: React.FC<TreeNodeItemProps> = ({
  node,
  depth,
  selectedPath,
  expandedPaths,
  onSelect,
  onToggleExpand,
  onAddFavorite,
  onDoubleClickRow,
  isSearching,
}) => {
  const isExpanded = isSearching ? true : expandedPaths.has(node.path);
  const isSelected = norm(selectedPath) === norm(node.path);
  const hasChildren = node.children && node.children.length > 0;
  const rowRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (isSelected && rowRef.current) {
      rowRef.current.scrollIntoView({ block: "nearest", behavior: "smooth" });
    }
  }, [isSelected]);

  return (
    <div className="tree-node-wrapper">
      <div
        ref={rowRef}
        className={`tree-row ${isSelected ? "selected" : ""}`}
        style={{ paddingLeft: `${depth * 18 + 12}px` }}
        onClick={() => onSelect(node.path)}
        onDoubleClick={async (e) => {
          e.stopPropagation();
          onSelect(node.path);
          if (onDoubleClickRow) {
            await onDoubleClickRow(node.path, node.name);
          }
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          onAddFavorite(node.name);
        }}
      >
        {/* Expand Arrow */}
        <span
          className={`tree-arrow ${hasChildren ? "has-children" : "leaf"} ${isExpanded ? "expanded" : ""}`}
          onClick={(e) => {
            e.stopPropagation();
            if (hasChildren) onToggleExpand(node.path, e);
          }}
        >
          {hasChildren ? "▶" : ""}
        </span>

        {/* Folder Icon */}
        <span className="tree-folder-icon">
          <FolderIcon size={16} color={isSelected ? "#000000" : "#9ca3af"} />
        </span>

        {/* Folder Name */}
        <span className="tree-folder-name" title={node.name}>
          {node.name}
        </span>
      </div>

      {/* Render Subfolders if Expanded */}
      {isExpanded && hasChildren && (
        <div className="tree-children-container">
          {node.children.map((child) => (
            <TreeNodeItem
              key={child.path}
              node={child}
              depth={depth + 1}
              selectedPath={selectedPath}
              expandedPaths={expandedPaths}
              onSelect={onSelect}
              onToggleExpand={onToggleExpand}
              onAddFavorite={onAddFavorite}
              onDoubleClickRow={onDoubleClickRow}
              isSearching={isSearching}
            />
          ))}
        </div>
      )}
    </div>
  );
};

function declOfNum(n: number, text_forms: [string, string, string]): string {
  n = Math.abs(n) % 100;
  const n1 = n % 10;
  if (n > 10 && n < 20) return text_forms[2];
  if (n1 > 1 && n1 < 5) return text_forms[1];
  if (n1 === 1) return text_forms[0];
  return text_forms[2];
}