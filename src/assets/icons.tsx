import React from "react";

interface IconProps extends React.SVGProps<SVGSVGElement> {
  size?: number;
  color?: string;
}

export const FlameIcon: React.FC<IconProps> = ({ size = 20, color = "#f97316", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" {...props}>
    <path
      d="M12 2C10.5 4.5 11 7 9.5 9C8 11 6 12 6 15C6 18.3 8.7 21 12 21C15.3 21 18 18.3 18 15C18 11 15 7.5 14 6C13.8 8.5 12.5 10 11.5 10C12.5 7 13 4 12 2Z"
      fill={color}
    />
  </svg>
);

export const FolderIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z" />
  </svg>
);

export const DownloaderIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
    <polyline points="7 10 12 15 17 10" />
    <line x1="12" y1="15" x2="12" y2="3" />
  </svg>
);

export const PlaylistIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <line x1="4" y1="6" x2="20" y2="6" />
    <line x1="4" y1="12" x2="20" y2="12" />
    <line x1="4" y1="18" x2="14" y2="18" />
  </svg>
);

export const RadioIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <circle cx="12" cy="12" r="3" />
    <path d="M6 12a6 6 0 0 1 12 0" />
    <path d="M3 12a9 9 0 0 1 18 0" />
    <circle cx="12" cy="12" r="7" strokeDasharray="2 4" opacity="0.3" />
  </svg>
);

export const ChatIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
    <circle cx="9" cy="10" r="1" fill={color} />
    <circle cx="12" cy="10" r="1" fill={color} />
    <circle cx="15" cy="10" r="1" fill={color} />
  </svg>
);

export const HeartIcon: React.FC<IconProps & { filled?: boolean }> = ({
  size = 20,
  color = "currentColor",
  filled = false,
  ...props
}) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill={filled ? color : "none"}
    stroke={color}
    strokeWidth="2"
    strokeLinecap="round"
    strokeLinejoin="round"
    {...props}
  >
    <path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z" />
  </svg>
);

export const StarIcon: React.FC<IconProps & { filled?: boolean }> = ({
  size = 20,
  color = "currentColor",
  filled = false,
  ...props
}) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 24 24"
    fill={filled ? color : "none"}
    stroke={color}
    strokeWidth="2"
    strokeLinecap="round"
    strokeLinejoin="round"
    {...props}
  >
    <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
  </svg>
);

export const ClockIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <circle cx="12" cy="12" r="9" />
    <polyline points="12 6 12 12 16 14" />
  </svg>
);

export const BarsIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <line x1="6" y1="4" x2="6" y2="20" />
    <line x1="12" y1="4" x2="12" y2="20" />
    <line x1="18" y1="4" x2="18" y2="20" />
  </svg>
);

export const CrownIcon: React.FC<IconProps> = ({ size = 16, color = "#cccccc", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill={color} stroke="none" {...props}>
    <path d="M4.5 17L3 7.5L8 12L12 5.5L16 12L21 7.5L19.5 17H4.5Z" />
    <rect x="4.5" y="18.5" width="15" height="2" rx="0.8" />
  </svg>
);

export const MoodStarIcon: React.FC<IconProps> = ({ size = 22, color = "#f59e0b", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill={color} stroke="none" filter="drop-shadow(0 2px 4px rgba(0,0,0,0.6))" {...props}>
    <polygon points="12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" />
  </svg>
);

export const SettingsIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
    <circle cx="12" cy="12" r="3" />
  </svg>
);

export const SimilarIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <line x1="5" y1="19" x2="13.8" y2="10.2" />
    <path d="M16 4L17 6.8L19.8 7.8L17 8.8L16 11.6L15 8.8L12.2 7.8L15 6.8Z" fill={color} stroke="none" />
    <path d="M8 4.2L8.6 5.8L10.2 6.4L8.6 7L8 8.6L7.4 7L5.8 6.4L7.4 5.8Z" fill={color} stroke="none" />
    <path d="M17.5 13.8L18.1 15.4L19.7 16L18.1 16.6L17.5 18.2L16.9 16.6L15.3 16L16.9 15.4Z" fill={color} stroke="none" />
  </svg>
);

export const PrevIcon: React.FC<IconProps> = ({ size = 24, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill={color} stroke="none" {...props}>
    <rect x="3" y="4" width="2.5" height="16" rx="1" />
    <polygon points="21 4 8.5 12 21 20 21 4" />
  </svg>
);

export const NextIcon: React.FC<IconProps> = ({ size = 24, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill={color} stroke="none" {...props}>
    <polygon points="3 4 15.5 12 3 20 3 4" />
    <rect x="18.5" y="4" width="2.5" height="16" rx="1" />
  </svg>
);

export const PlayIcon: React.FC<IconProps> = ({ size = 52, color = "#FFFFFF", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" {...props}>
    <path
      fillRule="evenodd"
      clipRule="evenodd"
      fill={color}
      d="M12 1a11 11 0 1 0 0 22 11 11 0 0 0 0-22z M8.85 6.15v11.7l9-5.85z"
    />
  </svg>
);

export const PauseIcon: React.FC<IconProps> = ({ size = 52, color = "#FFFFFF", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" {...props}>
    <path
      fillRule="evenodd"
      clipRule="evenodd"
      fill={color}
      d="M12 1a11 11 0 1 0 0 22 11 11 0 0 0 0-22z M8 6.5h3v11h-3z M13 6.5h3v11h-3z"
    />
  </svg>
);

export const RepeatIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <polyline points="17 1 21 5 17 9" />
    <path d="M3 11V9a4 4 0 0 1 4-4h14" />
    <polyline points="7 23 3 19 7 15" />
    <path d="M21 13v2a4 4 0 0 1-4 4H3" />
  </svg>
);

export const VolumeIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" fill={color} />
    <path d="M15.54 8.46a5 5 0 0 1 0 7.07" />
    <path d="M19.07 4.93a10 10 0 0 1 0 14.14" />
  </svg>
);

export const VolumeMuteIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" fill={color} />
    <line x1="22" y1="9" x2="16" y2="15" />
    <line x1="16" y1="9" x2="22" y2="15" />
  </svg>
);

export const WindowMinimizeIcon: React.FC<IconProps> = ({ size = 14, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" {...props}>
    <line x1="5" y1="12" x2="19" y2="12" />
  </svg>
);

export const WindowMaximizeIcon: React.FC<IconProps> = ({ size = 14, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <rect x="4" y="4" width="16" height="16" />
  </svg>
);

export const WindowRestoreIcon: React.FC<IconProps> = ({ size = 14, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <rect x="8" y="4" width="12" height="12" />
    <polyline points="4 8 4 20 16 20" />
  </svg>
);

export const WindowCloseIcon: React.FC<IconProps> = ({ size = 14, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" {...props}>
    <line x1="6" y1="6" x2="18" y2="18" />
    <line x1="6" y1="18" x2="18" y2="6" />
  </svg>
);

export const EqualizerIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke={color} strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" {...props}>
    <line x1="4" y1="21" x2="4" y2="14" />
    <line x1="4" y1="10" x2="4" y2="3" />
    <line x1="12" y1="21" x2="12" y2="12" />
    <line x1="12" y1="8" x2="12" y2="3" />
    <line x1="20" y1="21" x2="20" y2="16" />
    <line x1="20" y1="12" x2="20" y2="3" />
    <circle cx="4" cy="12" r="2" fill={color} />
    <circle cx="12" cy="10" r="2" fill={color} />
    <circle cx="20" cy="14" r="2" fill={color} />
  </svg>
);

export const YandexMusicIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg" {...props}>
    <path d="M16.5 3.5H11C7.96 3.5 5.5 5.63 5.5 8.25C5.5 10.87 7.96 13 11 13H16.5V20.5" stroke={color} strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M16.5 3.5V13" stroke={color} strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" />
    <path d="M11.5 13L6 20.5" stroke={color} strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);

export const FlacDownloaderIcon: React.FC<IconProps> = ({ size = 20, color = "currentColor", ...props }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg" {...props}>
    <circle cx="12" cy="12" r="9.5" stroke={color} strokeWidth="1.4" />
    <path d="M12 6.5v8m0 0l-3.5-3.5m3.5 3.5l3.5-3.5" stroke={color} strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    <rect x="6" y="17" width="12" height="2.2" rx="1.1" fill={color} />
  </svg>
);

