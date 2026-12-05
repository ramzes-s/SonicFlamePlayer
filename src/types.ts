export interface Track {
  id: string;
  title: string;
  artist: string;
  album: string;
  duration: number; // in seconds
  formattedDuration: string;
  coverUrl: string;
  isLossless: boolean;
  genres: string[];
  isFavorite: boolean;
  moodStar?: boolean;
  bitrate?: number;
  filePath?: string;
  dateAdded?: number;
  year?: number;
  trackNumber?: number;
}

export type SidebarTab =
  | "folder"
  | "downloader"
  | "playlists"
  | "radio"
  | "favorites"
  | "top"
  | "recently_added"
  | "library"
  | "settings";
