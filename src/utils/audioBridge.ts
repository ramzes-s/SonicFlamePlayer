/**
 * audioBridge.ts — Tauri IPC Bridge for Audio Playback, Crossfade & Equalizer
 */

import { invoke } from "@tauri-apps/api/core";
import { listen, type EventCallback, type UnlistenFn } from "@tauri-apps/api/event";

/**
 * Безопасная подписка на Tauri-события для React useEffect (устойчива к React.StrictMode).
 * Возвращает функцию отписки, которая корректно отменяет подписку даже если компонент
 * размонтировался до завершения асинхронного listen().
 */
export function safeListen<T = unknown>(
  event: string,
  handler: EventCallback<T>
): () => void {
  let cancelled = false;
  let unlisten: UnlistenFn | undefined;
  listen<T>(event, (ev) => {
    if (!cancelled) {
      handler(ev);
    }
  })
    .then((fn) => {
      if (cancelled) {
        fn();
      } else {
        unlisten = fn;
      }
    })
    .catch(() => {});
  return () => {
    cancelled = true;
    if (unlisten) {
      unlisten();
      unlisten = undefined;
    }
  };
}

export type LoudnessNormalizationMode = "off" | "all" | "quiet_only" | "loud_only";

export interface PlaybackStatus {
  state: "Playing" | "Paused" | "Stopped";
  position_ms: number;
  duration_ms: number;
  volume: number;
  crossfade_duration: number;
  fade_duration?: number;
  eq_enabled: boolean;
  eq_gains: number[];
  loudness_normalization_enabled?: boolean;
  loudness_normalization_mode?: LoudnessNormalizationMode;
  is_track_ended: boolean;
  track_end_seq?: number;
  active_filepath?: string | null;
}

export interface CurrentPlayingTrackInfo {
  filepath: string;
  title: string;
  artist: string;
  album: string;
  duration: number;
  genre: string;
  bitrate?: number | null;
  is_lossless?: boolean;
  is_favorite?: boolean;
  year?: number | null;
  track_number?: number | null;
}

export async function invokePlayTrack(
  path: string,
  startMs: number = 0,
  expectedDurationMs?: number,
  isAutoAdvance: boolean = false
): Promise<void> {
  await invoke("play_track", {
    path,
    startMs: Math.round(startMs || 0),
    expectedDurationMs: expectedDurationMs && expectedDurationMs > 0 ? Math.round(expectedDurationMs) : null,
    isAutoAdvance,
  });
}

export async function invokePause(): Promise<void> {
  try {
    await invoke("pause");
  } catch (err) {
    console.warn("invokePause:", err);
  }
}

export async function invokeResume(): Promise<void> {
  try {
    await invoke("resume");
  } catch (err) {
    console.warn("invokeResume:", err);
  }
}

export async function invokeStop(): Promise<void> {
  try {
    await invoke("stop");
  } catch (err) {
    console.warn("invokeStop:", err);
  }
}

export async function invokeSeek(positionMs: number): Promise<void> {
  try {
    await invoke("seek", { positionMs });
  } catch (err) {
    console.warn("invokeSeek:", err);
  }
}

export async function invokeSetVolume(volume: number): Promise<void> {
  try {
    await invoke("set_volume", { volume });
  } catch (err) {
    console.warn("invokeSetVolume:", err);
  }
}

export async function invokeSetCrossfadeDuration(durationSec: number): Promise<void> {
  try {
    await invoke("set_crossfade_duration", { durationSec });
  } catch (err) {
    console.warn("invokeSetCrossfadeDuration:", err);
  }
}

export async function invokeSetFadeDuration(durationSec: number): Promise<void> {
  try {
    await invoke("set_fade_duration_cmd", { durationSec });
  } catch (err) {
    console.warn("invokeSetFadeDuration:", err);
  }
}

export async function invokeSetLoudnessNormalizationMode(
  mode: LoudnessNormalizationMode
): Promise<void> {
  try {
    await invoke("set_loudness_normalization_mode_cmd", { mode });
  } catch (err) {
    console.warn("invokeSetLoudnessNormalizationMode:", err);
  }
}

export async function invokeGetCurrentPlayingTrackInfo(): Promise<CurrentPlayingTrackInfo | null> {
  try {
    return await invoke<CurrentPlayingTrackInfo | null>("get_current_playing_track_info_cmd");
  } catch (err) {
    console.warn("invokeGetCurrentPlayingTrackInfo:", err);
    return null;
  }
}

export async function invokeSetEqualizerGains(gains: number[]): Promise<void> {
  try {
    await invoke("set_equalizer_gains", { gains });
  } catch (err) {
    console.warn("invokeSetEqualizerGains:", err);
  }
}

export async function invokeSetEqualizerEnabled(enabled: boolean): Promise<void> {
  try {
    await invoke("set_equalizer_enabled", { enabled });
  } catch (err) {
    console.warn("invokeSetEqualizerEnabled:", err);
  }
}

export async function invokeApplyEqPreset(preset: string): Promise<number[] | null> {
  try {
    return await invoke<number[]>("apply_eq_preset", { preset });
  } catch (err) {
    console.warn("invokeApplyEqPreset:", err);
    return null;
  }
}

export async function invokeGetPlaybackStatus(): Promise<PlaybackStatus | null> {
  try {
    return await invoke<PlaybackStatus>("get_playback_status");
  } catch (err) {
    console.warn("invokeGetPlaybackStatus:", err);
    return null;
  }
}

export async function invokeAcknowledgeTrackEnded(seq: number, filepath?: string | null): Promise<void> {
  try {
    await invoke("acknowledge_track_ended_cmd", { seq, filepath: filepath || null });
  } catch (err) {
    console.warn("invokeAcknowledgeTrackEnded:", err);
  }
}

export interface ScanResultDto {
  total_found: number;
  updated: number;
  removed?: number;
  elapsed_ms: number;
  silent_if_unchanged?: boolean;
}

export async function invokeScanFolder(folderPath: string): Promise<ScanResultDto | null> {
  try {
    return await invoke<ScanResultDto>("scan_folder_cmd", { folderPath });
  } catch (err) {
    console.error("invokeScanFolder error:", err);
    throw err;
  }
}

export async function invokeGetPlaylistTracks(kind: string, limit?: number): Promise<any[]> {
  try {
    return await invoke<any[]>("get_playlist_tracks", { kind, limit });
  } catch (err) {
    console.warn("invokeGetPlaylistTracks error:", err);
    return [];
  }
}

export async function invokeGetTrackByFilepath(filepath: string): Promise<any | null> {
  try {
    return await invoke<any | null>("get_track_by_filepath_cmd", { filepath });
  } catch (err) {
    console.warn("invokeGetTrackByFilepath error:", err);
    return null;
  }
}

export async function invokeToggleFavorite(filepath: string): Promise<boolean> {
  try {
    return await invoke<boolean>("toggle_track_favorite_cmd", { filepath });
  } catch (err) {
    console.warn("invokeToggleFavorite error:", err);
    return false;
  }
}

export async function invokeSearchLibrary(query: string): Promise<any[]> {
  try {
    return await invoke<any[]>("search_library_cmd", { query });
  } catch (err) {
    console.warn("invokeSearchLibrary error:", err);
    return [];
  }
}

export async function invokeShowInFolder(filepath: string): Promise<void> {
  try {
    await invoke("show_in_folder", { filepath });
  } catch (err) {
    console.warn("invokeShowInFolder error:", err);
  }
}

export async function invokeDeleteFileToTrash(filepath: string): Promise<void> {
  try {
    await invoke("delete_file_to_trash", { filepath });
  } catch (err) {
    console.error("invokeDeleteFileToTrash error:", err);
  }
}

export interface TrackTagsDto {
  filepath: string;
  title: string;
  artist: string;
  album: string;
  genre: string;
  year?: number | null;
  track_number?: number | null;
  comment?: string | null;
  format: string;
  is_lossless: boolean;
  bitrate?: number | null;
  sample_rate?: number | null;
  duration_seconds: number;
  file_size_bytes: number;
  cover_base64?: string | null;
}

export interface OnlineCoverResultDto {
  artwork_url: string;
  title: string;
  artist: string;
  album: string;
  release_year?: number | null;
}

export async function invokeGetTrackTags(filepath: string): Promise<TrackTagsDto> {
  return await invoke<TrackTagsDto>("get_track_tags", { filepath });
}

export async function invokeSaveTrackTags(filepath: string, tags: TrackTagsDto): Promise<void> {
  await invoke("save_track_tags_cmd", { filepath, tags });
}

export async function invokeSearchOnlineCovers(query: string): Promise<OnlineCoverResultDto[]> {
  return await invoke<OnlineCoverResultDto[]>("search_online_covers_cmd", { query });
}

export interface PlaylistHeaderDto {
  id: string;
  name: string;
  kind: string;
  created_at: number;
  track_count: number;
}

export interface SessionStateDto {
  active_tab: string;
  active_playlist_id?: string | null;
  active_track_filepath?: string | null;
  position_ms: number;
  volume: number;
  is_repeat: boolean;
  eq_enabled: boolean;
  eq_preset?: string | null;
  eq_gains: number[];
}

export async function invokeCreateCustomPlaylist(name: string): Promise<PlaylistHeaderDto> {
  return await invoke<PlaylistHeaderDto>("create_custom_playlist_cmd", { name });
}

export async function invokeDeleteCustomPlaylist(id: string): Promise<void> {
  await invoke("delete_custom_playlist_cmd", { id });
}

export async function invokeRenameCustomPlaylist(id: string, name: string): Promise<void> {
  await invoke("rename_custom_playlist_cmd", { id, name });
}

export async function invokeGetCustomPlaylists(): Promise<PlaylistHeaderDto[]> {
  try {
    return await invoke<PlaylistHeaderDto[]>("get_custom_playlists_cmd");
  } catch (err) {
    console.warn("invokeGetCustomPlaylists error:", err);
    return [];
  }
}

export async function invokeAddTrackToCustomPlaylist(playlistId: string, filepath: string): Promise<void> {
  await invoke("add_track_to_custom_playlist_cmd", { playlistId, filepath });
}

export async function invokeRemoveTrackFromCustomPlaylist(playlistId: string, filepath: string): Promise<void> {
  await invoke("remove_track_from_custom_playlist_cmd", { playlistId, filepath });
}

export async function invokeSaveSessionState(session: SessionStateDto): Promise<void> {
  try {
    await invoke("save_session_state_cmd", { session });
  } catch (err) {
    console.warn("invokeSaveSessionState error:", err);
  }
}

export async function invokeGetSessionState(): Promise<SessionStateDto | null> {
  try {
    return await invoke<SessionStateDto | null>("get_session_state_cmd");
  } catch (err) {
    console.warn("invokeGetSessionState error:", err);
    return null;
  }
}

export async function invokeGetSimilarTracks(
  filepath: string,
  limit?: number,
  precision?: number,
  languageFilter?: string
): Promise<any[]> {
  try {
    return await invoke<any[]>("get_similar_tracks_cmd", {
      filepath,
      limit,
      precision,
      languageFilter,
    });
  } catch (err) {
    console.warn("invokeGetSimilarTracks error:", err);
    return [];
  }
}

export async function invokeAnalyzeTrack(filepath: string): Promise<any> {
  return await invoke("analyze_track_cmd", { filepath });
}

export async function invokeAnalyzeLibraryBatch(batchSize?: number): Promise<number> {
  try {
    return await invoke<number>("analyze_library_batch_cmd", { batchSize });
  } catch (err) {
    console.warn("invokeAnalyzeLibraryBatch error:", err);
    return 0;
  }
}

export interface DiscoveredPluginDto {
  name: string;
  display_name: string;
  author: string;
  version: string;
  description: string;
  settings_page: boolean;
  window_width: number;
  window_height: number;
  permissions: string[];
  has_ui: boolean;
  has_wasm: boolean;
  is_enabled: boolean;
  is_packed?: boolean;
  folder_path: string;
  sidebar_icon_svg?: string | null;
  mount_slot?: string | null;
}

export interface PluginUiBundleDto {
  name: string;
  display_name: string;
  version: string;
  author: string;
  window_width: number;
  window_height: number;
  permissions: string[];
  mount_slot?: string | null;
  ui_html: string;
}

export async function invokeGetPlugins(): Promise<DiscoveredPluginDto[]> {
  try {
    return await invoke<DiscoveredPluginDto[]>("get_plugins_cmd");
  } catch (err) {
    console.warn("invokeGetPlugins error:", err);
    return [];
  }
}

export async function invokeInstallPlugin(): Promise<DiscoveredPluginDto | null> {
  return await invoke<DiscoveredPluginDto | null>("install_plugin_cmd");
}

export async function invokeUpdatePlugin(name: string): Promise<DiscoveredPluginDto | null> {
  return await invoke<DiscoveredPluginDto | null>("update_plugin_cmd", { name });
}

export async function invokeRemovePlugin(name: string): Promise<void> {
  await invoke("remove_plugin_cmd", { name });
}

export async function invokeTogglePlugin(name: string, enabled: boolean): Promise<void> {
  await invoke("toggle_plugin_cmd", { name, enabled });
}

export async function invokeGetPluginUiBundle(name: string): Promise<PluginUiBundleDto> {
  return await invoke<PluginUiBundleDto>("get_plugin_ui_bundle_cmd", { name });
}

export async function invokeCallPluginAction(
  pluginName: string,
  action: string,
  payload?: string
): Promise<string> {
  return await invoke<string>("call_plugin_action_cmd", {
    pluginName,
    action,
    payload: payload ?? "{}",
  });
}

export async function invokeStopPluginPreview(): Promise<void> {
  try {
    await invoke("stop_plugin_preview_cmd");
  } catch {}
}

export async function invokeOpenPluginsFolder(): Promise<void> {
  await invoke("open_plugins_folder_cmd");
}

export interface VisualizerFrameDto {
  bands: number[];
  bass: number;
  mid: number;
  high: number;
  rms: number;
  beat: number;
  playing: boolean;
}

export async function invokeSetVisualizerActive(active: boolean): Promise<void> {
  try {
    await invoke("set_visualizer_active_cmd", { active });
  } catch {}
}

export interface DeezerTrackDto {
  id: number;
  title: string;
  artist: string;
  album: string;
  duration: number;
  cover_url: string;
  preview_url: string;
}

export interface YmTrackDto {
  id: string;
  title: string;
  artist: string;
  album: string;
  duration_ms: number;
  cover_url: string;
  genre: string;
  year: number;
}

export async function invokeSearchDeezerTracks(query: string): Promise<DeezerTrackDto[]> {
  try {
    return await invoke<DeezerTrackDto[]>("search_deezer_tracks_cmd", { query });
  } catch (err) {
    console.warn("invokeSearchDeezerTracks error:", err);
    return [];
  }
}

export async function invokeDownloadFlacTrack(
  trackId: number,
  title: string,
  artist: string,
  album: string,
  coverUrl?: string,
  previewUrl?: string,
  destFolder?: string
): Promise<string> {
  return await invoke<string>("download_flac_track_cmd", {
    trackId,
    title,
    artist,
    album,
    coverUrl,
    previewUrl,
    destFolder: destFolder || null,
  });
}

export async function invokeSearchYmTracks(query: string): Promise<YmTrackDto[]> {
  try {
    return await invoke<YmTrackDto[]>("search_ym_tracks_cmd", { query });
  } catch (err) {
    console.warn("invokeSearchYmTracks error:", err);
    return [];
  }
}

export async function invokeGetYmPreviewUrl(trackId: string): Promise<string> {
  return await invoke<string>("get_ym_preview_url_cmd", { trackId });
}

export async function invokeDownloadYmTrack(trackId: string, destFolder?: string): Promise<string> {
  return await invoke<string>("download_ym_track_cmd", {
    trackId,
    destFolder: destFolder || null,
  });
}

export interface LibraryTrackDto {
  filepath: string;
  title: string;
  artist: string;
  album: string;
  genre: string;
  folder: string;
  duration: number;
  formatted_duration: string;
  bitrate?: number | null;
  play_count: number;
  is_favorite: boolean;
  year?: number | null;
}

export interface LibraryArtistDto {
  name: string;
  track_count: number;
  sample_filepaths: string[];
}

export async function invokeGetLibraryTracks(): Promise<LibraryTrackDto[]> {
  try {
    return await invoke<LibraryTrackDto[]>("get_library_tracks_cmd");
  } catch (err) {
    console.warn("invokeGetLibraryTracks error:", err);
    return [];
  }
}

export async function invokeGetLibraryArtists(): Promise<LibraryArtistDto[]> {
  try {
    return await invoke<LibraryArtistDto[]>("get_library_artists_cmd");
  } catch (err) {
    console.warn("invokeGetLibraryArtists error:", err);
    return [];
  }
}

export async function invokeGetAllGenres(): Promise<string[]> {
  try {
    return await invoke<string[]>("get_all_genres_cmd");
  } catch (err) {
    console.warn("invokeGetAllGenres error:", err);
    return [];
  }
}


export interface LibraryStatsDto {
  total_tracks: number;
  total_size_bytes: number;
  analyzed_tracks: number;
  db_size_bytes?: number;
  cache_size_bytes?: number;
  app_version?: string;
  db_version?: string;
}

export interface ScanProgressPayload {
  phase: "discovering" | "indexing" | "finished";
  scanned: number;
  total: number;
  current_file: string;
  is_startup?: boolean;
}

export interface ScanStatusDto {
  is_scanning: boolean;
  progress: ScanProgressPayload | null;
}

export async function invokeGetScanStatus(): Promise<ScanStatusDto | null> {
  try {
    return await invoke<ScanStatusDto>("get_scan_status_cmd");
  } catch (err) {
    console.warn("invokeGetScanStatus error:", err);
    return null;
  }
}

export async function invokePickFolder(): Promise<string | null> {
  try {
    return await invoke<string | null>("pick_folder_cmd");
  } catch (err) {
    console.warn("invokePickFolder error:", err);
    return null;
  }
}

export async function invokeStartBackgroundScan(
  folderPath: string,
  clearExisting?: boolean,
  silentIfUnchanged?: boolean
): Promise<void> {
  await invoke("start_background_scan_cmd", { folderPath, clearExisting, silentIfUnchanged });
}

export async function invokeCancelScan(): Promise<void> {
  await invoke("cancel_scan_cmd");
}

export async function invokeGetLibraryFolder(): Promise<string | null> {
  try {
    return await invoke<string | null>("get_library_folder_cmd");
  } catch (err) {
    console.warn("invokeGetLibraryFolder error:", err);
    return null;
  }
}

export async function invokeGetLibraryStats(): Promise<LibraryStatsDto | null> {
  try {
    return await invoke<LibraryStatsDto>("get_library_stats_cmd");
  } catch (err) {
    console.warn("invokeGetLibraryStats error:", err);
    return null;
  }
}

export async function invokeResetDatabase(): Promise<void> {
  await invoke("reset_database_cmd");
}

export async function invokeCleanupMissingTracks(): Promise<number> {
  try {
    return await invoke<number>("cleanup_missing_tracks_cmd");
  } catch (err) {
    console.warn("invokeCleanupMissingTracks error:", err);
    return 0;
  }
}

export interface LibraryFolderDto {
  path: string;
  name: string;
  track_count: number;
  parent_path: string;
}

export async function invokeGetLibraryFolders(): Promise<LibraryFolderDto[]> {
  try {
    return await invoke<LibraryFolderDto[]>("get_library_folders_cmd");
  } catch (err) {
    console.warn("invokeGetLibraryFolders error:", err);
    return [];
  }
}

export async function invokeGetFolderTracks(folderPath: string): Promise<any[]> {
  try {
    return await invoke<any[]>("get_folder_tracks_cmd", { folderPath });
  } catch (err) {
    console.warn("invokeGetFolderTracks error:", err);
    return [];
  }
}

const coverMemoryCache = new Map<string, string | null>();
const inFlightCoverRequests = new Map<string, Promise<string | null>>();

export function clearCoverCache(filepath?: string) {
  if (filepath) {
    coverMemoryCache.delete(filepath);
    inFlightCoverRequests.delete(filepath);
  } else {
    coverMemoryCache.clear();
    inFlightCoverRequests.clear();
  }
}

export function getCachedTrackCover(filepath: string): string | undefined {
  if (!filepath) return undefined;
  const val = coverMemoryCache.get(filepath);
  return val || undefined;
}

export async function invokeGetTrackCover(filepath: string): Promise<string | null> {
  if (!filepath) return null;
  if (coverMemoryCache.has(filepath)) {
    const cached = coverMemoryCache.get(filepath);
    if (cached) return cached;
    // Allow re-check if cached null wasn't permanent, or return null cleanly
    return null;
  }
  const existing = inFlightCoverRequests.get(filepath);
  if (existing) {
    return existing;
  }

  const req = (async () => {
    try {
      const res = await invoke<string | null>("get_track_cover_cmd", { filepath });
      if (res) {
        coverMemoryCache.set(filepath, res);
      }
      return res;
    } catch (err) {
      console.warn("invokeGetTrackCover error:", err);
      return null;
    } finally {
      inFlightCoverRequests.delete(filepath);
    }
  })();

  inFlightCoverRequests.set(filepath, req);
  return req;
}

export interface ArtistCollageBatchItem {
  name: string;
  sample_filepaths: string[];
}

export interface ArtistCollageBatchResult {
  name: string;
  collage_data: string | null;
}

export async function invokeGetArtistCollagesBatch(
  requests: ArtistCollageBatchItem[]
): Promise<ArtistCollageBatchResult[]> {
  try {
    return await invoke<ArtistCollageBatchResult[]>("get_artist_collages_batch_cmd", {
      requests,
    });
  } catch (err) {
    console.warn("invokeGetArtistCollagesBatch error:", err);
    return [];
  }
}

export async function invokeClearCoverCache(): Promise<void> {
  coverMemoryCache.clear();
  await invoke("clear_cover_cache_cmd");
}

export async function invokeSaveSetting(key: string, value: string): Promise<void> {
  try {
    await invoke("save_setting_cmd", { key, value });
  } catch (err) {
    console.warn(`invokeSaveSetting ${key} error:`, err);
  }
}

export async function invokeGetSetting(key: string): Promise<string | null> {
  try {
    return await invoke<string | null>("get_setting_cmd", { key });
  } catch (err) {
    console.warn(`invokeGetSetting ${key} error:`, err);
    return null;
  }
}

export async function invokeGetAllSettings(): Promise<Record<string, string>> {
  try {
    return await invoke<Record<string, string>>("get_all_settings_cmd");
  } catch (err) {
    console.warn("invokeGetAllSettings error:", err);
    return {};
  }
}

export interface OnlineTrackMetadata {
  title: string;
  artist: string;
  album: string;
  genre: string;
  year?: number;
  track_number?: number;
  artwork_url?: string;
}

export interface OnlineTrackSearchResult {
  title: string;
  artist: string;
  album: string;
  genre: string;
  year?: number;
  track_number?: number;
  artwork_url?: string;
  source: string; // "Deezer" | "iTunes"
  duration_formatted: string;
  score: number;
  match_percentage: number;
  match_details?: string[];
}

export async function invokeSearchOnlineTrackMetadata(query: string): Promise<OnlineTrackMetadata[]> {
  try {
    return await invoke<OnlineTrackMetadata[]>("search_online_track_metadata_cmd", { query });
  } catch (err) {
    console.warn("invokeSearchOnlineTrackMetadata error:", err);
    return [];
  }
}

export async function invokeSearchOnlineTrackMatches(
  artist: string,
  title: string,
  duration: string = "",
  album?: string
): Promise<OnlineTrackSearchResult[]> {
  try {
    return await invoke<OnlineTrackSearchResult[]>("search_online_track_matches_cmd", {
      artist,
      title,
      album: album || null,
      duration,
    });
  } catch (err) {
    console.warn("invokeSearchOnlineTrackMatches error:", err);
    return [];
  }
}

export async function invokePickCoverImage(defaultDir?: string): Promise<string | null> {
  try {
    return await invoke<string | null>("pick_cover_image_cmd", { defaultDir: defaultDir || null });
  } catch (err) {
    console.warn("invokePickCoverImage error:", err);
    return null;
  }
}

export async function invokeMoveTrack(oldFilepath: string, destFolder: string): Promise<string> {
  return await invoke<string>("move_track_to_folder_cmd", { oldFilepath, destFolder });
}

export async function invokeRenameTrackFile(filepath: string, newNameWithoutExt: string): Promise<string> {
  return await invoke<string>("rename_track_file_cmd", { filepath, newNameWithoutExt });
}

export async function invokeIncrementTrackPlayCount(filepath: string): Promise<void> {
  await invoke("increment_track_play_count_cmd", { filepath });
}

export async function invokeDeleteTrack(filepath: string): Promise<void> {
  await invoke("delete_file_to_trash", { filepath });
}

export interface WebServerStatus {
  is_running: boolean;
  port: number;
  allow_remote_shutdown: boolean;
  local_ip: string;
  url: string;
}

export interface AnalysisStatus {
  analyzed_count: number;
  total_count: number;
  is_busy: boolean;
  percent: number;
}

export interface MainWindowLockState {
  locked: boolean;
  plugin_label?: string | null;
  plugin_title?: string | null;
}

export async function invokeGetMainWindowLockState(): Promise<MainWindowLockState | null> {
  try {
    return await invoke<MainWindowLockState>("get_main_window_lock_state_cmd");
  } catch (err) {
    console.warn("invokeGetMainWindowLockState error:", err);
    return null;
  }
}

export async function invokeOpenSubwindow(
  label: string,
  title: string,
  url: string,
  width: number,
  height: number
): Promise<void> {
  try {
    await invoke("open_subwindow_cmd", { label, title, url, width, height });
  } catch (err) {
    console.warn("invokeOpenSubwindow error:", err);
  }
}

export async function invokeCloseSubwindow(label: string): Promise<void> {
  try {
    await invoke("close_subwindow_cmd", { label });
  } catch (err) {
    console.warn("invokeCloseSubwindow error:", err);
  }
}

export async function invokeMinimizeToMiniWidget(): Promise<void> {
  try {
    await invoke("minimize_to_mini_widget_cmd");
  } catch (err) {
    console.warn("invokeMinimizeToMiniWidget error:", err);
  }
}

export async function invokeRestoreFromMiniWidget(): Promise<void> {
  try {
    await invoke("restore_from_mini_widget_cmd");
  } catch (err) {
    console.warn("invokeRestoreFromMiniWidget error:", err);
  }
}

export async function invokeStartWebServer(
  port: number = 8080,
  allowRemoteShutdown: boolean = false
): Promise<WebServerStatus | null> {
  try {
    return await invoke<WebServerStatus>("start_web_server_cmd", {
      port,
      allowRemoteShutdown,
    });
  } catch (err) {
    console.warn("invokeStartWebServer error:", err);
    return null;
  }
}

export async function invokeStopWebServer(): Promise<void> {
  try {
    await invoke("stop_web_server_cmd");
  } catch (err) {
    console.warn("invokeStopWebServer error:", err);
  }
}

export async function invokeGetWebServerStatus(): Promise<WebServerStatus | null> {
  try {
    return await invoke<WebServerStatus>("get_web_server_status_cmd");
  } catch (err) {
    console.warn("invokeGetWebServerStatus error:", err);
    return null;
  }
}

export async function invokeGetLocalIp(): Promise<string> {
  try {
    return await invoke<string>("get_local_ip_cmd");
  } catch {
    return "127.0.0.1";
  }
}

export interface SyncWebStatePayload {
  playlist?: Array<{
    filepath: string;
    title: string;
    artist: string;
    album: string;
    duration: number;
    genre: string;
    bitrate?: number | null;
    is_favorite: boolean;
  }>;
  playlist_title?: string;
  sort_mode?: string;
  repeat_mode?: string;
  accent_color?: string;
  current_index?: number;
  allow_remote_shutdown?: boolean;
}

export async function invokeSyncWebServerState(payload: SyncWebStatePayload): Promise<void> {
  try {
    await invoke("sync_web_server_state_cmd", { payload });
  } catch (err) {
    console.warn("invokeSyncWebServerState error:", err);
  }
}

export async function invokeGetAnalysisStatus(): Promise<AnalysisStatus | null> {
  try {
    return await invoke<AnalysisStatus>("get_analysis_status_cmd");
  } catch (err) {
    console.warn("invokeGetAnalysisStatus error:", err);
    return null;
  }
}

export async function invokeStartFullAnalysis(): Promise<void> {
  try {
    await invoke("start_full_analysis_cmd");
  } catch (err) {
    console.warn("invokeStartFullAnalysis error:", err);
  }
}

export async function invokeOpenExternalUrl(url: string): Promise<void> {
  try {
    await invoke("open_external_url_cmd", { url });
  } catch (err) {
    console.warn("invokeOpenExternalUrl error:", err);
  }
}

export interface AudioOutputDeviceDto {
  id: string;
  name: string;
  is_default: boolean;
}

export async function invokeGetAudioDevices(): Promise<AudioOutputDeviceDto[]> {
  try {
    return await invoke<AudioOutputDeviceDto[]>("get_audio_devices_cmd");
  } catch (err) {
    console.warn("invokeGetAudioDevices error:", err);
    return [];
  }
}

export async function invokeSetAudioOutputDevice(deviceId: string | null): Promise<void> {
  try {
    await invoke("set_audio_output_device_cmd", { deviceId: deviceId || null });
  } catch (err) {
    console.warn("invokeSetAudioOutputDevice error:", err);
  }
}

export interface AvailableUpdateInfo {
  version: string;
  tag_name: string;
  title: string;
  notes: string;
  published_at: string;
  release_url: string;
  setup_url: string | null;
  setup_name: string | null;
  setup_size: number | null;
}

export interface AppUpdateStateDto {
  current_version: string;
  has_update: boolean;
  available: AvailableUpdateInfo | null;
  last_check_at_ms: number | null;
  last_manual_check_at_ms: number | null;
  next_manual_check_at_ms: number | null;
  next_background_check_at_ms: number | null;
  rate_limited: boolean;
  performed_network_check: boolean;
  badge_dismissed: boolean;
  error: string | null;
}

export interface UpdateDownloadProgressPayload {
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number | null;
}

export async function invokeGetCachedUpdateState(): Promise<AppUpdateStateDto | null> {
  try {
    return await invoke<AppUpdateStateDto>("get_cached_update_state_cmd");
  } catch (err) {
    console.warn("invokeGetCachedUpdateState error:", err);
    return null;
  }
}

export async function invokeCheckAppUpdate(isManual: boolean): Promise<AppUpdateStateDto | null> {
  try {
    return await invoke<AppUpdateStateDto>("check_app_update_cmd", { isManual });
  } catch (err) {
    console.warn("invokeCheckAppUpdate error:", err);
    return null;
  }
}

export async function invokeDismissUpdateBadge(version: string): Promise<AppUpdateStateDto | null> {
  try {
    return await invoke<AppUpdateStateDto>("dismiss_update_badge_cmd", { version });
  } catch (err) {
    console.warn("invokeDismissUpdateBadge error:", err);
    return null;
  }
}

export async function invokeDownloadAndRunUpdate(url: string, fileName?: string): Promise<string> {
  return await invoke<string>("download_and_run_update_cmd", {
    url,
    fileName: fileName || null,
  });
}

export function invokeLogFrontendError(source: string, message: string): void {
  invoke("log_frontend_error_cmd", { source, message }).catch(() => {});
}

export async function invokeOpenErrorLog(): Promise<void> {
  await invoke("open_error_log_cmd");
}





