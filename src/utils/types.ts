// Mirrors of the backend's serialized types (see core/ and protocol/).

export type WallpaperKind = "video" | "gif" | "image" | "web" | "url" | "shader";
export type FitMode = "fill" | "fit" | "stretch" | "center";
export type PlayState = "playing" | "paused" | "stopped";
export type LayoutMode = "per_monitor" | "mirror" | "span";
export type PlaybackAction = "play" | "pause" | "stop" | "restart";
export type GpuPreference = "auto" | "high_performance" | "power_saving";
export type ThemeSetting = "system" | "dark" | "light";
export type PerformanceProfile = "auto" | "low" | "balanced" | "high" | "custom";
export type WallpaperOrigin = "local" | "builtin" | "package";

export interface Crop {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Adjustments {
  brightness: number;
  contrast: number;
  saturation: number;
  blur: number;
  opacity: number;
}

export interface PlaybackSettings {
  looping: boolean;
  muted: boolean;
  volume: number;
  speed: number;
}

export interface RenderSettings {
  fit: FitMode;
  crop: Crop;
  adjustments: Adjustments;
  playback: PlaybackSettings;
  background: [number, number, number];
}

export interface Wallpaper {
  id: string;
  title: string;
  kind: WallpaperKind;
  location: string;
  managed: boolean;
  contentHash: string | null;
  fileSize: number;
  width: number | null;
  height: number | null;
  fps: number | null;
  durationMs: number | null;
  codec: string | null;
  fileCreatedAt: number | null;
  importedAt: number;
  lastUsedAt: number | null;
  useCount: number;
  favorite: boolean;
  category: string;
  description: string;
  author: string;
  tags: string[];
  collections: string[];
  settings: RenderSettings;
  thumbnail: string | null;
  origin: WallpaperOrigin;
  originRef: string | null;
}

export interface WallpaperPatch {
  title?: string;
  favorite?: boolean;
  category?: string;
  description?: string;
  author?: string;
  tags?: string[];
  settings?: RenderSettings;
}

export interface Collection {
  id: string;
  name: string;
  createdAt: number;
  wallpaperIds: string[];
}

export interface Facets {
  tags: string[];
  categories: string[];
  count: number;
}

export interface ImportProgress {
  total: number;
  processed: number;
  imported: number;
  duplicates: number;
  failed: number;
  current: string | null;
}

export interface ImportReport {
  imported: string[];
  duplicates: string[];
  failures: { path: string; reason: string }[];
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface MonitorInfo {
  id: string;
  name: string;
  deviceName: string;
  rect: Rect;
  workArea: Rect;
  primary: boolean;
  refreshRate: number;
  scaleFactor: number;
}

export interface AdapterInfo {
  name: string;
  vendorId: number;
  deviceId: number;
  dedicatedVideoMemoryMb: number;
  sharedSystemMemoryMb: number;
  software: boolean;
}

export interface AssignmentState {
  wallpaperId: string;
  settings: RenderSettings;
  state: PlayState;
}

export type SourcePhase = "loading" | "playing" | "paused" | "suspended" | "stopped" | "static" | "error";

export interface SourceStatus {
  monitorIds: string[];
  location: string;
  phase: SourcePhase;
  message: string | null;
  width: number;
  height: number;
}

export type PauseReason =
  | "user_paused"
  | "fullscreen"
  | "maximized"
  | "game"
  | "on_battery"
  | "battery_saver"
  | "low_battery"
  | "remote_desktop"
  | "session_locked"
  | "display_off";

export type RendererStatus =
  | { state: "starting" }
  | { state: "running" }
  | { state: "restarting" }
  | { state: "stopped" }
  | { state: "failed"; message: string };

/** Renderer tuning. Field names are snake_case on the wire. */
export interface PerformanceConfig {
  fps_limit: number;
  render_scale: number;
  vram_budget_mb: number;
  vsync: boolean;
  gpu_preference: GpuPreference;
}

export interface DisplaySnapshot {
  layout: LayoutMode;
  shared: AssignmentState | null;
  assignments: Record<string, AssignmentState>;
  monitors: MonitorInfo[];
  statuses: SourceStatus[];
  userPaused: boolean;
  systemPaused: boolean;
  suspended: { all: boolean; monitors: string[] };
  reasons: PauseReason[];
  renderer: RendererStatus;
  adapter: AdapterInfo | null;
  profile: PerformanceProfile;
  performance: PerformanceConfig;
  muted: boolean;
}

export interface Settings {
  appearance: {
    theme: ThemeSetting;
    accent: string;
    language: string;
    reduceMotion: boolean;
  };
  startup: {
    launchWithWindows: boolean;
    startMinimized: boolean;
    restoreWallpaper: boolean;
    minimizeToTray: boolean;
  };
  performance: {
    profile: PerformanceProfile;
    custom: PerformanceConfig;
    gpuPreference: GpuPreference;
  };
  playback: {
    fit: FitMode;
    muted: boolean;
    volume: number;
  };
  autoPause: {
    fullscreen: boolean;
    maximized: boolean;
    games: boolean;
    onBattery: boolean;
    batterySaver: boolean;
    lowBattery: boolean;
    lowBatteryThreshold: number;
    remoteDesktop: boolean;
    gameExecutables: string[];
  };
  notifications: {
    enabled: boolean;
    autoPause: boolean;
    errors: boolean;
    imports: boolean;
  };
  library: {
    storageDir: string | null;
    copyOnImport: boolean;
  };
  cache: {
    maxSizeMb: number;
    thumbnailWidth: number;
  };
}

export interface HardwareInfo {
  adapter: AdapterInfo | null;
  hasBattery: boolean;
  cpuThreads: number;
}

export interface SystemInfo {
  version: string;
  portable: boolean;
  windowsBuild: number;
  windows11: boolean;
  dataDir: string;
  localDir: string;
  logsDir: string;
  storageDir: string;
  hardware: HardwareInfo;
  recommendedProfile: PerformanceProfile;
  systemLanguage: string;
  autostart: boolean;
}

export interface CacheUsage {
  thumbnails: number;
  webview: number;
  logs: number;
  total: number;
}
