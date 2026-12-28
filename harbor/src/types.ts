export type JellyPreset = 'suave' | 'gelatina' | 'extremo'
export type IconSizePreset = 'compacto' | 'estandar' | 'amplio'
export type LauncherHotkeyPreset = 'alt_space' | 'ctrl_space' | 'alt_q' | 'none'

export interface WindowItem {
  hwnd: number
  title: string
  pid: number
  exe_path: string
  launch_path: string
  app_id: string
  app_name: string
  is_focused: boolean
  is_minimized: boolean
  is_maximized: boolean
  icon: string | null
}

export interface PinnedApp {
  id: string
  name: string
  launch_path: string
  exe_path: string
  icon: string | null
}

export interface DockEntry {
  id: string
  name: string
  launchPath: string
  exePath: string
  icon: string | null
  pinned: boolean
  windows: WindowItem[]
  isFocused: boolean
}

export interface LauncherApp {
  name: string
  path: string
  target_exe: string | null
  icon: string | null
}

export interface AudioDeviceInfo {
  id: string
  name: string
  is_default: boolean
}

export interface AudioSessionInfo {
  pid: number
  name: string
  volume: number
  muted: boolean
}

export interface AudioState {
  volume: number
  muted: boolean
  sessions: AudioSessionInfo[]
  output_devices: AudioDeviceInfo[]
  input_devices: AudioDeviceInfo[]
}

export interface PowerStatus {
  has_battery: boolean
  percent: number
  charging: boolean
}

export interface PhoneLinkState {
  available: boolean
  device_name: string
  connected: boolean
  status_text: string
  battery_percent: number | null
  charging: boolean
  wallpaper_image: string | null
  frame_image: string | null
  screen_url: string | null
  messages_url: string | null
  calls_url: string | null
  photos_url: string | null
  file_transfer_url: string | null
  app_url: string | null
}

export interface DockSettings {
  smartAutoHide: boolean
  autoHideFullscreen: boolean
  hideNativeTaskbar: boolean
  launcherHotkey: LauncherHotkeyPreset
  closeOnOutsideClick: boolean
  glassOpacity: number
  jellyPreset: JellyPreset
  iconSize: IconSizePreset
  showHoverLabels: boolean
  showVolumeControl: boolean
  showDndControl: boolean
  showPhoneLink: boolean
  quickKillEnabled: boolean
  quickKillButton: number
}

export const DEFAULT_DOCK_SETTINGS: DockSettings = {
  smartAutoHide: true,
  autoHideFullscreen: true,
  hideNativeTaskbar: true,
  launcherHotkey: 'alt_space',
  closeOnOutsideClick: true,
  glassOpacity: 78,
  jellyPreset: 'gelatina',
  iconSize: 'estandar',
  showHoverLabels: true,
  showVolumeControl: true,
  showDndControl: true,
  showPhoneLink: true,
  quickKillEnabled: false,
  quickKillButton: 1,
}
