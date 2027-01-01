import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import {
  animate,
  AnimatePresence,
  motion,
  type MotionValue,
  type PanInfo,
  useMotionValue,
  useTransform,
} from 'framer-motion'
import {
  Bell,
  BellRing,
  Bluetooth,
  CalendarClock,
  ChevronDown,
  ChevronUp,
  Clock,
  Cpu,
  Disc3,
  ExternalLink,
  FolderOpen,
  Gamepad2,
  HeadphoneOff,
  Headphones,
  Keyboard,
  Mic,
  MicOff,
  Mouse,
  Music2,
  Pause,
  Phone,
  PhoneOff,
  Play,
  RotateCcw,
  Settings,
  SkipBack,
  SkipForward,
  Sparkles,
  Speaker,
  Square,
  Timer,
  Upload,
  Video,
  VideoOff,
  X,
} from 'lucide-react'
import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { TimerActionBridge } from './components/AntigravityChatTab'
import { MediaScrubber } from './components/MediaScrubber'
import type { MediaState } from './components/MusicLyricsTab'
import type { NotificationItem } from './components/NotificationsTab'
import type { AgyModel } from './components/SettingsOverlay'
import type { ShelfItem } from './components/ShelfTab'
import {
  type WeatherData,
  WeatherIcon,
} from './components/SystemWeatherTab'

const AntigravityChatTab = lazy(() =>
  import('./components/AntigravityChatTab').then((m) => ({ default: m.AntigravityChatTab })),
)
const ClockCalendarTab = lazy(() =>
  import('./components/ClockCalendarTab').then((m) => ({ default: m.ClockCalendarTab })),
)
const MusicLyricsTab = lazy(() =>
  import('./components/MusicLyricsTab').then((m) => ({ default: m.MusicLyricsTab })),
)
const NotificationsTab = lazy(() =>
  import('./components/NotificationsTab').then((m) => ({ default: m.NotificationsTab })),
)
const SettingsOverlay = lazy(() =>
  import('./components/SettingsOverlay').then((m) => ({ default: m.SettingsOverlay })),
)
const ShelfTab = lazy(() =>
  import('./components/ShelfTab').then((m) => ({ default: m.ShelfTab })),
)
const SystemWeatherTab = lazy(() =>
  import('./components/SystemWeatherTab').then((m) => ({ default: m.SystemWeatherTab })),
)
const TimersTab = lazy(() =>
  import('./components/TimersTab').then((m) => ({ default: m.TimersTab })),
)
import { useCalendarEvents } from './hooks/useCalendarEvents'
import { useLyrics } from './hooks/useLyrics'
import { type JellyPreset, type WidgetId, useSettings } from './hooks/useSettings'
import { formatCountdown, formatStopwatch, useTimers } from './hooks/useTimers'
import { readPersistentItem, writePersistentItem } from './utils/persistentStore'
import {
  playIncomingCallSound,
  playNotificationSound,
  playTimerCompleteSound,
} from './utils/sound'

type PageId = WidgetId
type QuickPageId = 'call' | 'music' | 'timers'

const QUICK_LABELS: Record<QuickPageId, string> = {
  call: 'Llamada',
  music: 'Música',
  timers: 'Temporizador',
}

const PAGES: { id: PageId; label: string; shortLabel: string }[] = [
  { id: 'clock', label: 'Hora', shortLabel: 'Hora' },
  { id: 'shelf', label: 'Archivos', shortLabel: 'Archivos' },
  { id: 'timers', label: 'Temporizadores', shortLabel: 'Timer' },
  { id: 'music', label: 'Música', shortLabel: 'Música' },
  { id: 'chat', label: 'Antigravity', shortLabel: 'IA' },
  { id: 'system', label: 'Sistema & Clima', shortLabel: 'Sistema' },
  { id: 'notifications', label: 'Notificaciones', shortLabel: 'Avisos' },
]

function renderPageTabIcon(id: PageId) {
  switch (id) {
    case 'clock':
      return <Clock className="h-3.5 w-3.5 shrink-0" />
    case 'shelf':
      return <FolderOpen className="h-3.5 w-3.5 shrink-0" />
    case 'timers':
      return <Timer className="h-3.5 w-3.5 shrink-0" />
    case 'music':
      return <Music2 className="h-3.5 w-3.5 shrink-0" />
    case 'chat':
      return <Sparkles className="h-3.5 w-3.5 shrink-0" />
    case 'system':
      return <Cpu className="h-3.5 w-3.5 shrink-0" />
    case 'notifications':
      return <Bell className="h-3.5 w-3.5 shrink-0" />
  }
}

const NOTIF_DISMISSED_KEY = 'zenith.notifDismissed.v1'

function loadDismissedNotifIds(): Set<number> {
  const arr = readPersistentItem<unknown>(NOTIF_DISMISSED_KEY)
  return Array.isArray(arr) ? new Set(arr.filter((x) => typeof x === 'number')) : new Set()
}

function saveDismissedNotifIds(ids: Set<number>) {
  const trimmed = Array.from(ids).slice(-200)
  writePersistentItem(NOTIF_DISMISSED_KEY, trimmed)
}

const PILL_W_IDLE = 272
const PILL_W_CALL_AVATARS = 336
const PILL_W_LYRICS = 438
const PILL_W_MAX = 620
const PILL_W_NOTIF = 406
const PILL_W_QUICK = 414

let cachedPillMeasureCtx: CanvasRenderingContext2D | null = null

function measurePillTextWidth(text: string): number {
  if (!text) return 0
  if (typeof document !== 'undefined') {
    if (!cachedPillMeasureCtx) {
      const canvas = document.createElement('canvas')
      cachedPillMeasureCtx = canvas.getContext('2d')
      if (cachedPillMeasureCtx) {
        cachedPillMeasureCtx.font =
          '500 11.5px "Plus Jakarta Sans", "Segoe UI Variable Text", -apple-system, sans-serif'
      }
    }
    if (cachedPillMeasureCtx) {
      return Math.ceil(cachedPillMeasureCtx.measureText(text).width)
    }
  }
  return Math.ceil(text.length * 6.4)
}
const QUICK_STAGE_W = PILL_W_QUICK - 32
const QUICK_PAGE_GAP = 16
const QUICK_STRIDE = QUICK_STAGE_W + QUICK_PAGE_GAP
const PILL_H = 38
const NOTIF_H = 76
const INCOMING_CALL_H = 144
const CALL_PANEL_H = 136
const CALL_PANEL_AVATARS_H = 178
const TIMER_PANEL_H = 148
const MUSIC_PANEL_H = 160
const MUSIC_PANEL_LYRIC_H = 222
const QUICK_DOTS_EXTRA_H = 22
const CARD_W = 592
const CARD_H = 476

interface DiscordParticipant {
  id: string
  username: string
  avatar_url: string
  muted: boolean
  deafened: boolean
}

interface DiscordVoiceState {
  connected: boolean
  channel_name: string | null
  participants: DiscordParticipant[]
  self_mute: boolean
  self_deaf: boolean
}

const EMPTY_DISCORD_VOICE: DiscordVoiceState = {
  connected: false,
  channel_name: null,
  participants: [],
  self_mute: false,
  self_deaf: false,
}

interface WindowsNotification {
  id: number
  app: string
  app_id?: string
  title: string
  body: string
  icon?: string | null
  timestamp_ms?: number
}

interface IncomingCallPayload {
  id: number
  app: string
  app_id: string
  caller: string
  subtitle: string
  icon?: string | null
  is_video: boolean
  accept_label?: string | null
  decline_label?: string | null
  accept_protocol?: string | null
  decline_protocol?: string | null
  persistent_toast: boolean
  timestamp_ms: number
}

interface BluetoothDevice {
  name: string
  battery: number | null
  kind: 'earbuds' | 'headphones' | 'mouse' | 'keyboard' | 'gamepad' | 'speaker' | 'generic'
}

function getBatteryColor(level: number): string {
  if (level <= 15) return '#F87171'
  if (level <= 30) return '#FBBF24'
  return '#34D399'
}

function BluetoothKindIcon({
  kind,
  className,
}: {
  kind: BluetoothDevice['kind']
  className?: string
}) {
  if (kind === 'earbuds' || kind === 'headphones') return <Headphones className={className} />
  if (kind === 'mouse') return <Mouse className={className} />
  if (kind === 'keyboard') return <Keyboard className={className} />
  if (kind === 'gamepad') return <Gamepad2 className={className} />
  if (kind === 'speaker') return <Speaker className={className} />
  return <Bluetooth className={className} />
}

interface CallState {
  active: boolean
  app: string
  started_at_ms: number
  camera_active: boolean
  mic_muted: boolean
  speaker_muted: boolean
}

const EMPTY_CALL: CallState = {
  active: false,
  app: '',
  started_at_ms: 0,
  camera_active: false,
  mic_muted: false,
  speaker_muted: false,
}

function formatCallDuration(startedAtMs: number, nowMs: number): string {
  if (!startedAtMs || nowMs <= startedAtMs) return '00:00'
  const totalSecs = Math.floor((nowMs - startedAtMs) / 1000)
  const h = Math.floor(totalSecs / 3600)
  const m = Math.floor((totalSecs % 3600) / 60)
  const s = totalSecs % 60
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
  }
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
}

function isDiscordAppName(app: string): boolean {
  const lower = app.toLowerCase()
  return lower.includes('discord') || lower.includes('vesktop')
}

function getAppAccent(app: string): string {
  const lower = app.toLowerCase()
  if (lower.includes('whatsapp')) return '#25D366'
  if (lower.includes('discord') || lower.includes('vesktop')) return '#5865F2'
  if (lower.includes('telegram')) return '#2AABEE'
  if (lower.includes('spotify')) return '#1DB954'
  if (lower.includes('slack')) return '#E01E5A'
  if (lower.includes('teams')) return '#6264A7'
  if (lower.includes('steam')) return '#66C0F4'
  return '#34D399'
}

function AppBrandGlyph({ app, className }: { app: string; className?: string }) {
  const lower = app.toLowerCase()
  if (lower.includes('discord') || lower.includes('vesktop')) {
    return (
      <svg viewBox="0 0 24 24" fill="currentColor" className={className}>
        <path d="M20.317 4.37a19.791 19.791 0 0 0-4.885-1.515.074.074 0 0 0-.079.037c-.21.375-.444.864-.608 1.25a18.27 18.27 0 0 0-5.487 0 12.64 12.64 0 0 0-.617-1.25.077.077 0 0 0-.079-.037A19.736 19.736 0 0 0 3.677 4.37a.07.07 0 0 0-.032.027C.533 9.046-.32 13.58.099 18.057a.082.082 0 0 0 .031.057 19.9 19.9 0 0 0 5.993 3.03.078.078 0 0 0 .084-.028c.462-.63.874-1.295 1.226-1.994.021-.041.001-.09-.041-.106a13.107 13.107 0 0 1-1.872-.892.077.077 0 0 1-.008-.128 10.2 10.2 0 0 0 .372-.292.074.074 0 0 1 .077-.01c3.928 1.793 8.18 1.793 12.062 0a.074.074 0 0 1 .078.01c.12.098.246.198.373.292a.077.077 0 0 1-.006.127 12.299 12.299 0 0 1-1.873.892.077.077 0 0 0-.041.107c.36.698.772 1.362 1.225 1.993a.076.076 0 0 0 .084.028 19.839 19.839 0 0 0 6.002-3.03.077.077 0 0 0 .032-.054c.5-5.177-.838-9.674-3.549-13.66a.061.061 0 0 0-.031-.028zM8.02 15.33c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.956-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.956 2.418-2.157 2.418zm7.975 0c-1.183 0-2.157-1.085-2.157-2.419 0-1.333.955-2.419 2.157-2.419 1.21 0 2.176 1.096 2.157 2.42 0 1.333-.946 2.418-2.157 2.418z" />
      </svg>
    )
  }
  if (lower.includes('whatsapp')) {
    return (
      <svg viewBox="0 0 24 24" fill="currentColor" className={className}>
        <path d="M12.031 2C6.504 2 2.01 6.494 2.01 12.02c0 1.766.462 3.49 1.338 5.01L2 22l5.095-1.336a9.97 9.97 0 0 0 4.936 1.298h.004c5.526 0 10.02-4.494 10.02-10.02C22.055 6.416 17.558 2 12.031 2zm5.815 14.17c-.246.693-1.44 1.324-1.992 1.404-.508.074-1.168.105-1.884-.122-.434-.138-.99-.322-1.703-.63-2.996-1.293-4.953-4.307-5.102-4.506-.15-.198-1.218-1.62-1.218-3.09 0-1.472.771-2.195 1.044-2.494.274-.299.597-.374.796-.374.199 0 .398.002.573.01.184.009.43-.07.673.514.249.598.847 2.069.921 2.219.075.15.125.324.025.523-.1.199-.15.324-.299.498-.15.175-.315.39-.449.524-.15.149-.306.311-.131.61.174.299.776 1.28 1.667 2.075 1.145 1.021 2.11 1.338 2.409 1.487.299.15.473.125.648-.075.174-.199.747-.872.946-1.171.199-.299.398-.249.672-.149.274.1 1.744.822 2.043.972.299.15.498.224.573.349.075.125.075.723-.172 1.416z" />
      </svg>
    )
  }
  return <Bell className={className} />
}
const STAGE_W = CARD_W - 32
const PAGE_GAP = 18
const STRIDE = STAGE_W + PAGE_GAP

const EMPTY_MEDIA: MediaState = {
  has_session: false,
  title: '',
  artist: '',
  album: '',
  is_playing: false,
  position_secs: 0,
  duration_secs: 0,
  thumbnail: null,
}

function getJellyTransition(preset: JellyPreset) {
  if (preset === 'suave') {
    return {
      width: { type: 'spring' as const, stiffness: 360, damping: 28, mass: 0.9 },
      height: { type: 'spring' as const, stiffness: 320, damping: 26, mass: 0.9 },
      y: { type: 'spring' as const, stiffness: 340, damping: 28, mass: 0.85 },
      opacity: { duration: 0.16 },
      borderBottomLeftRadius: { type: 'spring' as const, stiffness: 300, damping: 26 },
      borderBottomRightRadius: { type: 'spring' as const, stiffness: 300, damping: 26 },
    }
  }
  if (preset === 'extremo') {
    return {
      width: { type: 'spring' as const, stiffness: 340, damping: 9.5, mass: 0.95 },
      height: { type: 'spring' as const, stiffness: 220, damping: 8.5, mass: 1 },
      y: { type: 'spring' as const, stiffness: 300, damping: 18, mass: 0.9 },
      opacity: { duration: 0.15 },
      borderBottomLeftRadius: { type: 'spring' as const, stiffness: 240, damping: 12 },
      borderBottomRightRadius: { type: 'spring' as const, stiffness: 240, damping: 12 },
    }
  }
  return {
    width: { type: 'spring' as const, stiffness: 320, damping: 14, mass: 0.9 },
    height: { type: 'spring' as const, stiffness: 235, damping: 12, mass: 0.95 },
    y: { type: 'spring' as const, stiffness: 320, damping: 22, mass: 0.88 },
    opacity: { duration: 0.16 },
    borderBottomLeftRadius: { type: 'spring' as const, stiffness: 260, damping: 16 },
    borderBottomRightRadius: { type: 'spring' as const, stiffness: 260, damping: 16 },
  }
}

const PAGE_SPRING = {
  type: 'spring' as const,
  stiffness: 290,
  damping: 23,
  mass: 0.85,
}

function PageSlide({
  index,
  trackX,
  children,
}: {
  index: number
  trackX: MotionValue<number>
  children: React.ReactNode
}) {
  const center = -index * STRIDE
  const inputRange = [center - STRIDE, center, center + STRIDE]

  const scale = useTransform(trackX, inputRange, [0.89, 1, 0.89])
  const opacity = useTransform(trackX, inputRange, [0.35, 1, 0.35])
  const rotateY = useTransform(trackX, inputRange, [12, 0, -12])

  return (
    <motion.div
      style={{
        width: STAGE_W,
        scale,
        opacity,
        rotateY,
        transformPerspective: 900,
      }}
      className="h-full shrink-0"
    >
      {children}
    </motion.div>
  )
}

function QuickSlide({
  index,
  trackX,
  children,
}: {
  index: number
  trackX: MotionValue<number>
  children: React.ReactNode
}) {
  const center = -index * QUICK_STRIDE
  const inputRange = [center - QUICK_STRIDE, center, center + QUICK_STRIDE]

  const scale = useTransform(trackX, inputRange, [0.9, 1, 0.9])
  const opacity = useTransform(trackX, inputRange, [0.35, 1, 0.35])
  const rotateY = useTransform(trackX, inputRange, [10, 0, -10])

  return (
    <motion.div
      style={{
        width: QUICK_STAGE_W,
        scale,
        opacity,
        rotateY,
        transformPerspective: 900,
      }}
      className="h-full shrink-0"
    >
      {children}
    </motion.div>
  )
}

export function App() {
  const { settings, updateSetting, resetSettings } = useSettings()
  const [expanded, setExpanded] = useState(false)
  const [carouselVisible, setCarouselVisible] = useState(false)
  const [hudVisible, setHudVisible] = useState(true)
  const [quickPanelOpen, setQuickPanelOpen] = useState(false)
  const [activeQuickId, setActiveQuickId] = useState<QuickPageId>('call')
  const [hoveredQuickDot, setHoveredQuickDot] = useState<number | null>(null)
  const [hoverExpandCharging, setHoverExpandCharging] = useState(false)
  const [settingsOpen, setSettingsOpen] = useState(false)
  const [activePageId, setActivePageId] = useState<PageId>('clock')
  const [agyStreaming, setAgyStreaming] = useState(false)
  const [agyStatus, setAgyStatus] = useState<string | null>(null)
  const [activeNotif, setActiveNotif] = useState<WindowsNotification | null>(null)
  const [doNotDisturb, setDoNotDisturb] = useState(false)
  const [incomingCall, setIncomingCall] = useState<IncomingCallPayload | null>(null)
  const [incomingCallBusy, setIncomingCallBusy] = useState<'accept' | 'decline' | null>(null)
  const [notifHistory, setNotifHistory] = useState<NotificationItem[]>([])
  const [notifHistoryLoading, setNotifHistoryLoading] = useState(false)
  const dismissedNotifIdsRef = useRef<Set<number>>(loadDismissedNotifIds())
  const viewingNotifTabRef = useRef(false)
  const [callState, setCallState] = useState<CallState>(EMPTY_CALL)
  const [btDevices, setBtDevices] = useState<BluetoothDevice[]>([])
  const [weather, setWeather] = useState<WeatherData | null>(null)
  const [weatherLoading, setWeatherLoading] = useState(false)
  const [weatherError, setWeatherError] = useState<string | null>(null)
  const [discordVoice, setDiscordVoice] = useState<DiscordVoiceState>(EMPTY_DISCORD_VOICE)
  const [discordRpcUser, setDiscordRpcUser] = useState<string | null>(null)
  const [discordRpcConnecting, setDiscordRpcConnecting] = useState(false)
  const [discordRpcError, setDiscordRpcError] = useState<string | null>(null)
  const [discordSecretInput, setDiscordSecretInput] = useState('')
  const [discordSecretStatus, setDiscordSecretStatus] = useState<{
    has_client_secret: boolean
    has_tokens: boolean
  }>({ has_client_secret: false, has_tokens: false })
  const [agyModels, setAgyModels] = useState<AgyModel[]>([])
  const [agyModelsLoading, setAgyModelsLoading] = useState(false)
  const [shelfItems, setShelfItems] = useState<ShelfItem[]>([])
  const [fileDragOver, setFileDragOver] = useState(false)
  const [outboundDragging, setOutboundDragging] = useState(false)
  const outboundDragRef = useRef(false)
  const [shelfToast, setShelfToast] = useState<string | null>(null)
  const [now, setNow] = useState(() => new Date())
  const [media, setMedia] = useState<MediaState>(EMPTY_MEDIA)
  const [smoothPos, setSmoothPos] = useState(0)
  const lastSyncRef = useRef<{ pos: number; at: number; trackKey: string; playing: boolean }>({
    pos: 0,
    at: Date.now(),
    trackKey: '',
    playing: false,
  })
  const seekHoldUntilRef = useRef<number>(0)
  const notifTimerRef = useRef<number | null>(null)
  const incomingCallTimerRef = useRef<number | null>(null)
  const suppressIncomingUntilRef = useRef<number>(0)
  const hoverExpandTimerRef = useRef<number | null>(null)
  const manualCloseAtRef = useRef<number>(0)
  const hoverExpandBlockedUntilLeaveRef = useRef<boolean>(false)
  const wheelLockRef = useRef<number>(0)
  const quickWheelLockRef = useRef<number>(0)
  const expandedAtRef = useRef<number>(0)
  const expandedRef = useRef<boolean>(expanded)
  expandedRef.current = expanded
  const shelfToastTimerRef = useRef<number | null>(null)
  const captureGuardRef = useRef<boolean>(false)
  const cardRef = useRef<HTMLDivElement | null>(null)
  const trackX = useMotionValue(0)
  const quickTrackX = useMotionValue(0)

  const jellyTransition = useMemo(
    () => getJellyTransition(settings.jellyPreset),
    [settings.jellyPreset],
  )

  const timer = useTimers(
    () => {
      playTimerCompleteSound(settings.notificationSoundVolume)
    },
    expanded && activePageId === 'timers',
  )

  const handleAgyTimerAction = useCallback(
    (act: TimerActionBridge) => {
      if (act.type === 'timer_start') {
        timer.startCustom(act.seconds ?? 300, act.label)
      } else if (act.type === 'timer_pause') {
        timer.pause()
      } else if (act.type === 'timer_stop') {
        timer.stop()
      }
    },
    [timer],
  )

  useEffect(() => {
    const unlistenPromise = listen<{
      action?: string
      seconds?: number
      label?: string
    }>('external-timer-cmd', (ev) => {
      const cmd = ev.payload
      if (!cmd || !cmd.action) return
      if (cmd.action === 'start') {
        timer.startCustom(cmd.seconds ?? 300, cmd.label)
      } else if (cmd.action === 'pause') {
        timer.pause()
      } else if (cmd.action === 'stop') {
        timer.stop()
      }
    })
    return () => {
      void unlistenPromise.then((u) => u())
    }
  }, [timer])

  const lyricsState = useLyrics(
    settings.showMusicHud && media.has_session,
    media.artist,
    media.title,
    smoothPos,
  )
  const calendarState = useCalendarEvents(settings.calendars)
  // Detect upcoming calendar event within the next 15 minutes (or started <= 5 min ago)
  const upcomingEvent = useMemo(() => {
    if (!settings.showUpcomingEvents || calendarState.events.length === 0) return null
    const todayKey = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(
      now.getDate(),
    ).padStart(2, '0')}`
    const nowMins = now.getHours() * 60 + now.getMinutes()

    let best: { title: string; minsUntil: number; color: string } | null = null
    for (const ev of calendarState.events) {
      if (ev.date !== todayKey || ev.all_day || !ev.start_time) continue
      const [hh, mm] = ev.start_time.split(':').map(Number)
      if (Number.isNaN(hh) || Number.isNaN(mm)) continue
      const diff = hh * 60 + mm - nowMins
      if (diff >= -5 && diff <= 15) {
        if (!best || diff < best.minsUntil) {
          best = { title: ev.title, minsUntil: diff, color: ev.color }
        }
      }
    }
    return best
  }, [settings.showUpcomingEvents, calendarState.events, now])

  const hasDiscordAvatars =
    settings.showDiscordCallHud &&
    discordVoice.connected &&
    discordVoice.participants.length > 0
  const isCallStateAllowed =
    callState.active &&
    (isDiscordAppName(callState.app) ? settings.showDiscordCallHud : settings.showCallHud)
  const isCallActive = isCallStateAllowed || hasDiscordAvatars
  const musicActive = settings.showMusicHud && media.has_session
  const musicPlaying = musicActive && media.is_playing
  const hasCallMusicConflict = isCallActive && musicPlaying
  const showCallInPill =
    isCallActive && !(hasCallMusicConflict && settings.hudConflictPriority === 'music')
  const showMusicInPill = musicActive && !showCallInPill
  const showCompactCallChip = isCallActive && !showCallInPill
  const showCompactMusicChip = musicActive && !showMusicInPill
  const isTimerActive =
    timer.status === 'running' || timer.status === 'paused' || timer.status === 'finished'
  const isStopwatchActive =
    timer.stopwatchStatus === 'running' || timer.stopwatchStatus === 'paused'
  const showTimerChip = isTimerActive || isStopwatchActive

  const quickPages = useMemo<QuickPageId[]>(() => {
    const pages: QuickPageId[] = []
    if (timer.status === 'finished') {
      pages.push('timers')
    }
    if (settings.hudConflictPriority === 'music') {
      if (musicActive) pages.push('music')
      if (isCallActive) pages.push('call')
    } else {
      if (isCallActive) pages.push('call')
      if (musicActive) pages.push('music')
    }
    if (timer.status !== 'finished' && (isTimerActive || isStopwatchActive)) {
      pages.push('timers')
    }
    return pages
  }, [
    isCallActive,
    musicActive,
    settings.hudConflictPriority,
    isTimerActive,
    isStopwatchActive,
    timer.status,
  ])
  const showIncomingCall = !expanded && Boolean(incomingCall)
  const showQuickPanel =
    !expanded && !showIncomingCall && quickPanelOpen && quickPages.length > 0
  const quickIndex = Math.max(0, quickPages.indexOf(activeQuickId))
  const effectiveQuickId: QuickPageId | null = showQuickPanel
    ? (quickPages[quickIndex] ?? quickPages[0] ?? null)
    : null
  const showNotifBanner = !expanded && !showIncomingCall && !showQuickPanel && Boolean(activeNotif)
  const previewNextLyric =
    lyricsState.nextLine ??
    (lyricsState.activeIndex < 0 ? (lyricsState.syncedLines[0]?.text ?? null) : null)
  const showMusicPanelLyric =
    settings.hudLyrics &&
    lyricsState.syncedLines.length > 0 &&
    Boolean(lyricsState.currentLine || previewNextLyric)
  const hasSyncedLyrics =
    settings.showMusicHud &&
    settings.hudLyrics &&
    media.has_session &&
    lyricsState.syncedLines.length > 0
  const showHudLyrics =
    settings.showMusicHud &&
    settings.hudLyrics &&
    !showCallInPill &&
    media.has_session &&
    media.is_playing &&
    Boolean(lyricsState.currentLine)
  const visiblePages = useMemo(() => {
    const filtered = PAGES.filter(
      (p) => settings.enabledWidgets[p.id] && (p.id !== 'music' || settings.showMusicHud),
    )
    return filtered.length > 0 ? filtered : [PAGES[0]]
  }, [settings.enabledWidgets, settings.showMusicHud])
  const visiblePagesRef = useRef(visiblePages)
  visiblePagesRef.current = visiblePages
  const pageIndex = Math.max(
    0,
    visiblePages.findIndex((p) => p.id === activePageId),
  )
  const activePageIdRef = useRef<PageId>(activePageId)
  activePageIdRef.current = activePageId
  useEffect(() => {
    const currentId = activePageIdRef.current
    const idx = visiblePages.findIndex((p) => p.id === currentId)
    if (idx < 0) {
      setActivePageId(visiblePages[0]?.id ?? 'clock')
      trackX.set(0)
      return
    }
    trackX.set(-idx * STRIDE)
  }, [visiblePages, trackX])

  const visibleBtDevices = settings.showBluetoothHud ? btDevices.slice(0, 2) : []
  const showHudWeather = settings.showWeatherHud && Boolean(weather)
  const unreadNotifCount = useMemo(
    () => notifHistory.reduce((acc, n) => acc + (n.unread ? 1 : 0), 0),
    [notifHistory],
  )
  const btExtraW =
    (showTimerChip ? 66 : 0) +
    (showCompactCallChip ? 30 : 0) +
    (showCompactMusicChip ? 30 : 0) +
    (visibleBtDevices.length > 0 ? visibleBtDevices.length * 56 + 10 : 0) +
    (showHudWeather ? 46 : 0) +
    (unreadNotifCount > 0 ? 44 : 0)

  const quickDotsExtra = quickPages.length > 1 ? QUICK_DOTS_EXTRA_H : 0
  const leftClusterW = 104 + btExtraW
  const baseCollapsedW = showIncomingCall || showQuickPanel
    ? PILL_W_QUICK
    : showNotifBanner
      ? PILL_W_NOTIF
      : hasDiscordAvatars && showCallInPill
        ? PILL_W_CALL_AVATARS
        : upcomingEvent && !showCallInPill && !agyStreaming
          ? 360
          : showHudLyrics
            ? PILL_W_LYRICS
            : PILL_W_IDLE

  let collapsedW: number
  if (showIncomingCall || showQuickPanel || showNotifBanner) {
    collapsedW = baseCollapsedW
  } else if (settings.pillSizeMode === 'manual') {
    collapsedW = Math.max(260, Math.min(PILL_W_MAX, Math.round(settings.pillManualWidth)))
  } else if (showHudLyrics && lyricsState.currentLine) {
    const lyricTextW = measurePillTextWidth(lyricsState.currentLine)
    const rawW = leftClusterW + lyricTextW + 52
    const stepped = Math.ceil(rawW / 16) * 16
    collapsedW = Math.max(Math.max(464, leftClusterW + 210), Math.min(PILL_W_MAX, stepped))
  } else if (showMusicInPill && !showCallInPill && !agyStreaming && !upcomingEvent) {
    const titleTextW = measurePillTextWidth(media.title || '')
    const rawW = leftClusterW + titleTextW + 52
    const stepped = Math.ceil(rawW / 16) * 16
    collapsedW = Math.max(Math.max(336, baseCollapsedW + btExtraW), Math.min(540, stepped))
  } else {
    collapsedW = Math.min(480, baseCollapsedW + btExtraW)
  }
  if (!showIncomingCall && !showQuickPanel && !showNotifBanner && (fileDragOver || shelfToast)) {
    collapsedW = Math.max(collapsedW, 376)
  }
  const collapsedH = showIncomingCall
    ? INCOMING_CALL_H
    : showQuickPanel
      ? (effectiveQuickId === 'call'
          ? hasDiscordAvatars
            ? CALL_PANEL_AVATARS_H
            : CALL_PANEL_H
          : effectiveQuickId === 'timers'
            ? TIMER_PANEL_H
            : showMusicPanelLyric
              ? MUSIC_PANEL_LYRIC_H
              : MUSIC_PANEL_H) + quickDotsExtra
      : showNotifBanner
        ? NOTIF_H
        : PILL_H

  useEffect(() => {
    void invoke('update_pill_bounds', { width: collapsedW, height: collapsedH }).catch(() => {})
  }, [collapsedW, collapsedH])

  const loadWeather = useCallback(async () => {
    setWeatherLoading(true)
    setWeatherError(null)
    try {
      const data = await invoke<WeatherData>('get_weather', {
        city: settings.weatherCity.trim() ? settings.weatherCity.trim() : null,
      })
      setWeather(data)
    } catch (err) {
      setWeatherError(String(err))
    } finally {
      setWeatherLoading(false)
    }
  }, [settings.weatherCity])

  useEffect(() => {
    const startTimer = window.setTimeout(() => void loadWeather(), 1800)
    const id = setInterval(() => void loadWeather(), 15 * 60 * 1000)
    return () => {
      window.clearTimeout(startTimer)
      clearInterval(id)
    }
  }, [loadWeather])

  // Poll connected Bluetooth devices with battery level every 15s (deferred after initial paint)
  useEffect(() => {
    if (!settings.showBluetoothHud) {
      setBtDevices([])
      return
    }
    let active = true
    const pollBt = async () => {
      try {
        const list = await invoke<BluetoothDevice[]>('get_bluetooth_devices')
        if (!active) return
        setBtDevices((prev) =>
          prev.length === list.length &&
          prev.every(
            (d, i) =>
              d.name === list[i].name &&
              d.battery === list[i].battery &&
              d.kind === list[i].kind,
          )
            ? prev
            : list,
        )
      } catch {
        // Ignore
      }
    }
    const startTimer = window.setTimeout(() => void pollBt(), 2000)
    const id = setInterval(() => void pollBt(), 30000)
    return () => {
      active = false
      window.clearTimeout(startTimer)
      clearInterval(id)
    }
  }, [settings.showBluetoothHud])

  useEffect(() => {
    let active = true
    void invoke<{ has_client_secret: boolean; has_tokens: boolean }>('get_discord_secret_status')
      .then((st) => {
        if (active && st) setDiscordSecretStatus(st)
      })
      .catch(() => {})
    return () => {
      active = false
    }
  }, [])

  const handleConnectDiscordRpc = useCallback(async () => {
    setDiscordRpcConnecting(true)
    setDiscordRpcError(null)
    try {
      const res = await invoke<{
        username: string
        has_client_secret: boolean
        has_tokens: boolean
      }>('connect_discord_rpc', {
        clientId: settings.discordClientId,
        clientSecret: discordSecretInput.trim() || null,
      })
      setDiscordRpcUser(res.username)
      setDiscordSecretStatus({
        has_client_secret: res.has_client_secret,
        has_tokens: res.has_tokens,
      })
      setDiscordSecretInput('')
      setDiscordVoice((prev) => ({ ...prev, connected: true }))
    } catch (err) {
      setDiscordRpcError(String(err))
    } finally {
      setDiscordRpcConnecting(false)
    }
  }, [settings.discordClientId, discordSecretInput])

  const handleDisconnectDiscordRpc = useCallback(async () => {
    await invoke('disconnect_discord_rpc').catch(() => {})
    setDiscordRpcUser(null)
    setDiscordSecretStatus((prev) => ({ ...prev, has_tokens: false }))
    setDiscordVoice(EMPTY_DISCORD_VOICE)
    setDiscordRpcError(null)
  }, [])

  const handleClearDiscordSecret = useCallback(async () => {
    await invoke('disconnect_discord_rpc').catch(() => {})
    await invoke<{ has_client_secret: boolean; has_tokens: boolean }>('clear_discord_secrets', {
      clearClientSecret: true,
    })
      .then((st) => {
        if (st) setDiscordSecretStatus(st)
      })
      .catch(() => {
        setDiscordSecretStatus({ has_client_secret: false, has_tokens: false })
      })
    setDiscordSecretInput('')
    setDiscordRpcUser(null)
    setDiscordVoice(EMPTY_DISCORD_VOICE)
    setDiscordRpcError(null)
  }, [])

  // Auto-reconnect silently on startup & retry until Discord Desktop is ready (using DPAPI-stored tokens)
  useEffect(() => {
    if (
      !settings.showDiscordCallHud ||
      !settings.discordRpcEnabled ||
      !settings.discordClientId.trim() ||
      !discordSecretStatus.has_tokens ||
      discordVoice.connected
    ) {
      return
    }
    let cancelled = false
    let inFlight = false
    const tryReconnect = async () => {
      if (cancelled || inFlight) return
      inFlight = true
      try {
        const res = await invoke<{
          username: string
          has_client_secret: boolean
          has_tokens: boolean
        }>('reconnect_discord_rpc', {
          clientId: settings.discordClientId,
        })
        if (cancelled) return
        setDiscordRpcUser(res.username)
        setDiscordRpcError(null)
        setDiscordSecretStatus({
          has_client_secret: res.has_client_secret,
          has_tokens: res.has_tokens,
        })
        setDiscordVoice((prev) => ({ ...prev, connected: true }))
      } catch {
        // Discord Desktop may still be starting up; retry silently on next interval
      } finally {
        inFlight = false
      }
    }
    const startTimer = window.setTimeout(() => void tryReconnect(), 2000)
    const retryInterval = window.setInterval(() => void tryReconnect(), 12_000)
    return () => {
      cancelled = true
      window.clearTimeout(startTimer)
      window.clearInterval(retryInterval)
    }
  }, [
    settings.showDiscordCallHud,
    settings.discordRpcEnabled,
    settings.discordClientId,
    discordSecretStatus.has_tokens,
    discordVoice.connected,
  ])

  // Poll Discord RPC voice participants when connected
  useEffect(() => {
    if (!settings.showDiscordCallHud) {
      setDiscordVoice(EMPTY_DISCORD_VOICE)
      return
    }
    if (!discordVoice.connected) return
    let active = true
    const pollVoice = async () => {
      try {
        const vs = await invoke<DiscordVoiceState>('get_discord_voice_state')
        if (!active) return
        setDiscordVoice((prev) =>
          prev.connected === vs.connected &&
          prev.channel_name === vs.channel_name &&
          prev.self_mute === vs.self_mute &&
          prev.self_deaf === vs.self_deaf &&
          prev.participants.length === vs.participants.length
            ? prev
            : vs,
        )
        if (!vs.connected) {
          setDiscordRpcUser(null)
        }
      } catch {
        // Ignore
      }
    }
    void pollVoice()
    const id = setInterval(() => void pollVoice(), 4000)
    return () => {
      active = false
      clearInterval(id)
    }
  }, [settings.showDiscordCallHud, discordVoice.connected])

  // Poll active microphone/camera call state
  useEffect(() => {
    if (!settings.showCallHud && !settings.showDiscordCallHud) {
      setCallState(EMPTY_CALL)
      void invoke('set_call_panel_visible', { visible: false }).catch(() => {})
      return
    }
    let active = true
    const pollCall = async () => {
      try {
        const st = await invoke<CallState>('get_call_state', {
          includeGeneral: settings.showCallHud,
          includeDiscord: settings.showDiscordCallHud,
        })
        if (!active) return
        setCallState((prev) =>
          prev.active === st.active &&
          prev.app === st.app &&
          prev.mic_muted === st.mic_muted &&
          prev.speaker_muted === st.speaker_muted &&
          prev.camera_active === st.camera_active
            ? prev
            : st,
        )
      } catch {
        // Ignore transient errors
      }
    }
    const startTimer = window.setTimeout(() => void pollCall(), 1500)
    const id = setInterval(() => void pollCall(), callState.active ? 1500 : 3500)
    return () => {
      active = false
      window.clearTimeout(startTimer)
      clearInterval(id)
    }
  }, [settings.showCallHud, settings.showDiscordCallHud, callState.active])

  const activeQuickIdRef = useRef<QuickPageId>(activeQuickId)
  activeQuickIdRef.current = activeQuickId

  const clearHoverExpandTimer = useCallback(() => {
    if (hoverExpandTimerRef.current !== null) {
      window.clearTimeout(hoverExpandTimerRef.current)
      hoverExpandTimerRef.current = null
    }
    setHoverExpandCharging(false)
  }, [])

  const setQuickPanel = useCallback(
    (open: boolean, target?: QuickPageId) => {
      clearHoverExpandTimer()
      if (!open) {
        manualCloseAtRef.current = Date.now()
        setQuickPanelOpen(false)
        setHoveredQuickDot(null)
        return
      }
      if (quickPages.length === 0) return
      const desired = target && quickPages.includes(target) ? target : quickPages[0]
      const idx = Math.max(0, quickPages.indexOf(desired))
      setActiveQuickId(desired)
      setHoveredQuickDot(null)
      quickTrackX.set(-idx * QUICK_STRIDE)
      expandedAtRef.current = Date.now()
      setQuickPanelOpen(true)
    },
    [quickPages, quickTrackX, clearHoverExpandTimer],
  )

  const prevTimerStatusRef = useRef(timer.status)
  useEffect(() => {
    const prev = prevTimerStatusRef.current
    prevTimerStatusRef.current = timer.status
    if (timer.status === 'finished' && prev !== 'finished') {
      setHudVisible(true)
      if (!expandedRef.current) {
        setQuickPanel(true, 'timers')
      }
    }
  }, [timer.status, setQuickPanel])

  const goToQuickPage = useCallback(
    (nextIndex: number, instant = false) => {
      if (quickPages.length === 0) return
      const clamped = Math.max(0, Math.min(quickPages.length - 1, nextIndex))
      const nextId = quickPages[clamped]
      setActiveQuickId(nextId)
      const targetX = -clamped * QUICK_STRIDE
      if (instant) {
        quickTrackX.set(targetX)
      } else {
        animate(quickTrackX, targetX, PAGE_SPRING)
      }
    },
    [quickPages, quickTrackX],
  )

  useEffect(() => {
    if (quickPages.length === 0) {
      if (quickPanelOpen) {
        setQuickPanelOpen(false)
        setHoveredQuickDot(null)
      }
      return
    }
    const curr = activeQuickIdRef.current
    const idx = quickPages.indexOf(curr)
    if (idx < 0) {
      setActiveQuickId(quickPages[0])
      quickTrackX.set(0)
    } else {
      quickTrackX.set(-idx * QUICK_STRIDE)
    }
  }, [quickPages, quickPanelOpen, quickTrackX])

  useEffect(() => {
    const callOrTimerVis =
      showQuickPanel && (effectiveQuickId === 'call' || effectiveQuickId === 'timers')
    const musicVis = showQuickPanel && effectiveQuickId === 'music'
    if (musicVis) {
      void invoke('set_music_panel_visible', { visible: true }).catch(() => {})
      void invoke('set_call_panel_visible', { visible: false }).catch(() => {})
    } else {
      void invoke('set_call_panel_visible', { visible: callOrTimerVis }).catch(() => {})
      void invoke('set_music_panel_visible', { visible: false }).catch(() => {})
    }
  }, [showQuickPanel, effectiveQuickId])

  const handleMediaControl = async (
    e: React.MouseEvent,
    action: 'play_pause' | 'next' | 'previous',
  ) => {
    e.stopPropagation()
    try {
      await invoke('media_control', { action })
    } catch {
      // Ignore if media session disappeared
    }
  }

  const handleMediaSeek = useCallback(
    (targetSecs: number) => {
      const dur = media.duration_secs > 0 ? media.duration_secs : targetSecs
      const clamped = Math.max(0, Math.min(dur, targetSecs))
      seekHoldUntilRef.current = Date.now() + 1400
      lastSyncRef.current = {
        ...lastSyncRef.current,
        pos: clamped,
        at: Date.now(),
        playing: media.is_playing,
      }
      setSmoothPos(clamped)
      void invoke('media_seek', { positionSecs: clamped }).catch(() => {})
    },
    [media.duration_secs, media.is_playing],
  )

  const effectiveMicMuted = hasDiscordAvatars
    ? discordVoice.self_mute || discordVoice.self_deaf
    : callState.mic_muted
  const effectiveDeafened = hasDiscordAvatars ? discordVoice.self_deaf : callState.speaker_muted

  const handleToggleMic = async (e: React.MouseEvent) => {
    e.stopPropagation()
    try {
      if (hasDiscordAvatars) {
        const [newMute, newDeaf] = await invoke<[boolean, boolean]>('discord_toggle_mute')
        setDiscordVoice((prev) => ({ ...prev, self_mute: newMute, self_deaf: newDeaf }))
      } else {
        const muted = await invoke<boolean>('toggle_mic_mute')
        setCallState((prev) => ({ ...prev, mic_muted: muted }))
      }
    } catch {
      // Ignore
    }
  }

  const handleToggleDeafen = async (e: React.MouseEvent) => {
    e.stopPropagation()
    try {
      if (hasDiscordAvatars) {
        const [newMute, newDeaf] = await invoke<[boolean, boolean]>('discord_toggle_deafen')
        setDiscordVoice((prev) => ({ ...prev, self_mute: newMute, self_deaf: newDeaf }))
      } else {
        const [spkMuted, micMuted] = await invoke<[boolean, boolean]>('toggle_deafen')
        setCallState((prev) => ({ ...prev, speaker_muted: spkMuted, mic_muted: micMuted }))
      }
    } catch {
      // Ignore
    }
  }

  const handleFocusCall = async (e: React.MouseEvent) => {
    e.stopPropagation()
    const targetApp = callState.app || (hasDiscordAvatars ? 'Discord' : '')
    if (!targetApp) return
    try {
      await invoke('focus_call_window', { appName: targetApp })
      setQuickPanel(false)
    } catch {
      // Ignore
    }
  }

  const dismissNotification = useCallback(() => {
    if (notifTimerRef.current) {
      window.clearTimeout(notifTimerRef.current)
      notifTimerRef.current = null
    }
    setActiveNotif(null)
    void invoke('set_notification_banner_visible', { visible: false }).catch(() => {})
  }, [])

  const dismissIncomingCall = useCallback(
    (suppressMs = 0) => {
      clearHoverExpandTimer()
      manualCloseAtRef.current = Date.now()
      hoverExpandBlockedUntilLeaveRef.current = true
      if (suppressMs > 0) {
        suppressIncomingUntilRef.current = Date.now() + suppressMs
        void invoke('suppress_incoming_call_alerts', { ms: suppressMs }).catch(() => {})
      }
      if (incomingCallTimerRef.current) {
        window.clearTimeout(incomingCallTimerRef.current)
        incomingCallTimerRef.current = null
      }
      setIncomingCall(null)
      setIncomingCallBusy(null)
      void invoke('set_incoming_call_visible', { visible: false }).catch(() => {})
    },
    [clearHoverExpandTimer],
  )

  const handleRespondIncomingCall = useCallback(
    async (e: React.MouseEvent, action: 'accept' | 'decline') => {
      e.stopPropagation()
      if (!incomingCall || incomingCallBusy) return
      const payload = {
        appName: incomingCall.app,
        appId: incomingCall.app_id || null,
        action,
        acceptLabel: incomingCall.accept_label ?? null,
        declineLabel: incomingCall.decline_label ?? null,
        protocolUri:
          action === 'accept'
            ? (incomingCall.accept_protocol ?? null)
            : (incomingCall.decline_protocol ?? null),
      }
      setIncomingCallBusy(action)
      dismissIncomingCall(10000)
      try {
        await invoke('respond_incoming_call', payload)
      } catch {
        // Ignore
      }
    },
    [incomingCall, incomingCallBusy, dismissIncomingCall],
  )

  const loadNotificationHistory = useCallback(async () => {
    setNotifHistoryLoading(true)
    try {
      const items = await invoke<WindowsNotification[]>('get_notification_history', { limit: 45 })
      const dismissed = dismissedNotifIdsRef.current
      setNotifHistory((prev) => {
        const unreadById = new Map(prev.map((n) => [n.id, Boolean(n.unread)]))
        const byId = new Map<number, NotificationItem>()
        for (const n of prev) {
          if (!dismissed.has(n.id)) {
            byId.set(n.id, n)
          }
        }
        for (const raw of items) {
          if (dismissed.has(raw.id)) continue
          byId.set(raw.id, {
            id: raw.id,
            app: raw.app,
            app_id: raw.app_id,
            title: raw.title,
            body: raw.body,
            icon: raw.icon,
            timestamp_ms: raw.timestamp_ms ?? Date.now(),
            unread: unreadById.get(raw.id) ?? false,
          })
        }
        return Array.from(byId.values())
          .sort((a, b) => b.timestamp_ms - a.timestamp_ms || b.id - a.id)
          .slice(0, 60)
      })
    } catch {
      // Ignore
    } finally {
      setNotifHistoryLoading(false)
    }
  }, [])

  useEffect(() => {
    const startTimer = window.setTimeout(() => void loadNotificationHistory(), 1200)
    return () => window.clearTimeout(startTimer)
  }, [loadNotificationHistory])

  useEffect(() => {
    const unlistenPromise = listen<boolean>('overlay-visible', (ev) => {
      setHudVisible(ev.payload)
    })
    return () => {
      void unlistenPromise.then((u) => u())
    }
  }, [])

  useEffect(() => {
    const viewing = expanded && activePageId === 'notifications'
    viewingNotifTabRef.current = viewing
    if (viewing) {
      setNotifHistory((prev) =>
        prev.some((n) => n.unread) ? prev.map((n) => (n.unread ? { ...n, unread: false } : n)) : prev,
      )
    }
  }, [expanded, activePageId])

  const handleDismissHistoryItem = useCallback((id: number) => {
    dismissedNotifIdsRef.current.add(id)
    saveDismissedNotifIds(dismissedNotifIdsRef.current)
    setNotifHistory((prev) => prev.filter((n) => n.id !== id))
  }, [])

  const handleClearHistory = useCallback(() => {
    setNotifHistory((prev) => {
      for (const n of prev) {
        dismissedNotifIdsRef.current.add(n.id)
      }
      saveDismissedNotifIds(dismissedNotifIdsRef.current)
      return []
    })
  }, [])

  useEffect(() => {
    let active = true
    void invoke<boolean>('get_do_not_disturb')
      .then((enabled) => {
        if (active) setDoNotDisturb(enabled)
      })
      .catch(() => {})
    const unlistenPromise = listen<boolean>('dnd-changed', (ev) => {
      setDoNotDisturb(ev.payload)
    })
    return () => {
      active = false
      void unlistenPromise.then((u) => u())
    }
  }, [])

  // Listen to Windows toast notifications
  useEffect(() => {
    if (!settings.showNotifications || doNotDisturb) {
      dismissNotification()
      return
    }

    const unlistenPromise = listen<WindowsNotification>('windows-notification', (event) => {
      const incoming = event.payload
      const entry: NotificationItem = {
        id: incoming.id,
        app: incoming.app,
        app_id: incoming.app_id,
        title: incoming.title,
        body: incoming.body,
        icon: incoming.icon,
        timestamp_ms: incoming.timestamp_ms ?? Date.now(),
        unread: !viewingNotifTabRef.current,
      }
      setNotifHistory((prev) => {
        const next = [entry, ...prev.filter((n) => n.id !== entry.id)]
        return next.slice(0, 60)
      })

      if (notifTimerRef.current) {
        window.clearTimeout(notifTimerRef.current)
      }
      if (settings.notificationSound) {
        playNotificationSound(settings.notificationSoundPreset, settings.notificationSoundVolume)
      }
      setActiveNotif(incoming)
      void invoke('set_notification_banner_visible', { visible: true }).catch(() => {})
      notifTimerRef.current = window.setTimeout(() => {
        setActiveNotif(null)
        void invoke('set_notification_banner_visible', { visible: false }).catch(() => {})
      }, 5500)
    })

    return () => {
      void unlistenPromise.then((u) => u())
    }
  }, [
    settings.showNotifications,
    doNotDisturb,
    settings.notificationSound,
    settings.notificationSoundPreset,
    settings.notificationSoundVolume,
    dismissNotification,
  ])

  const incomingCallIdRef = useRef<number | null>(null)
  incomingCallIdRef.current = incomingCall?.id ?? null
  const isCallActiveRef = useRef<boolean>(isCallActive)
  isCallActiveRef.current = isCallActive

  // Listen to incoming calls from Discord, WhatsApp, Teams, Phone Link, etc.
  useEffect(() => {
    if (!settings.showCallHud && !settings.showDiscordCallHud) {
      dismissIncomingCall()
      return
    }

    const unlistenIncoming = listen<IncomingCallPayload>('incoming-call', (event) => {
      const incoming = event.payload
      const allowed = isDiscordAppName(incoming.app)
        ? settings.showDiscordCallHud
        : settings.showCallHud
      if (!allowed) return
      if (Date.now() < suppressIncomingUntilRef.current) return
      if (isCallActiveRef.current) return
      if (incomingCallIdRef.current === incoming.id) return

      dismissNotification()
      setQuickPanelOpen(false)
      if (incomingCallTimerRef.current) {
        window.clearTimeout(incomingCallTimerRef.current)
      }
      setIncomingCallBusy(null)
      setIncomingCall(incoming)
      void invoke('set_incoming_call_visible', { visible: true }).catch(() => {})

      if (settings.notificationSound) {
        playIncomingCallSound(settings.notificationSoundVolume)
      }

      incomingCallTimerRef.current = window.setTimeout(() => {
        dismissIncomingCall()
      }, 30000)
    })

    const unlistenEnded = listen<number>('incoming-call-ended', (event) => {
      if (incomingCallIdRef.current === event.payload) {
        dismissIncomingCall()
      }
    })

    return () => {
      void unlistenIncoming.then((u) => u())
      void unlistenEnded.then((u) => u())
    }
  }, [
    settings.showCallHud,
    settings.showDiscordCallHud,
    settings.notificationSound,
    settings.notificationSoundVolume,
    dismissNotification,
    dismissIncomingCall,
  ])

  // Auto-dismiss ringing card once a live call connects
  useEffect(() => {
    if (isCallActive && incomingCall) {
      dismissIncomingCall()
    }
  }, [isCallActive, incomingCall, dismissIncomingCall])

  const loadAgyModels = useCallback(async () => {
    setAgyModelsLoading(true)
    try {
      const list = await invoke<AgyModel[]>('list_agy_models')
      setAgyModels(list)
    } catch {
      // Keep existing list on error
    } finally {
      setAgyModelsLoading(false)
    }
  }, [])

  useEffect(() => {
    void loadAgyModels()
  }, [loadAgyModels])

  useEffect(() => {
    if (expanded) {
      setCarouselVisible(true)
      return
    }
    const id = window.setTimeout(() => setCarouselVisible(false), 240)
    return () => window.clearTimeout(id)
  }, [expanded])

  // Tick every 1s only when seconds / live timers are actually visible; otherwise tick once per minute.
  const needsPerSecondTick =
    showCallInPill ||
    (showQuickPanel && effectiveQuickId === 'call') ||
    (expanded && (activePageId === 'clock' || activePageId === 'notifications'))

  useEffect(() => {
    if (needsPerSecondTick) {
      setNow(new Date())
      const id = window.setInterval(() => setNow(new Date()), 1000)
      return () => window.clearInterval(id)
    }

    let intervalId: number | null = null
    const nowDate = new Date()
    const msToNextMin = (60 - nowDate.getSeconds()) * 1000 - nowDate.getMilliseconds() + 50
    const timeoutId = window.setTimeout(() => {
      setNow(new Date())
      intervalId = window.setInterval(() => setNow(new Date()), 60000)
    }, Math.max(200, msToNextMin))

    return () => {
      window.clearTimeout(timeoutId)
      if (intervalId !== null) window.clearInterval(intervalId)
    }
  }, [needsPerSecondTick])

  useEffect(() => {
    if (!settings.showMusicHud) {
      setMedia(EMPTY_MEDIA)
      setSmoothPos(0)
      return
    }
    let active = true
    const poll = async () => {
      try {
        const state = await invoke<MediaState>('get_media_state')
        if (!active) return
        setMedia((prev) =>
          prev.has_session === state.has_session &&
          prev.title === state.title &&
          prev.artist === state.artist &&
          prev.album === state.album &&
          prev.is_playing === state.is_playing &&
          prev.duration_secs === state.duration_secs &&
          (prev.thumbnail?.length ?? 0) === (state.thumbnail?.length ?? 0)
            ? prev
            : state,
        )

        const nowMs = Date.now()
        const nextTrackKey = `${state.artist}::${state.title}`
        const prev = lastSyncRef.current
        const currentEst = prev.playing ? prev.pos + (nowMs - prev.at) / 1000 : prev.pos

        const trackChanged = nextTrackKey !== prev.trackKey
        const playStateChanged = state.is_playing !== prev.playing
        const drift = Math.abs(state.position_secs - currentEst)
        const withinSeekHold = nowMs < seekHoldUntilRef.current && !trackChanged && !playStateChanged

        if (!withinSeekHold && (trackChanged || playStateChanged || !state.is_playing || drift > 1.0)) {
          lastSyncRef.current = {
            pos: state.position_secs,
            at: nowMs,
            trackKey: nextTrackKey,
            playing: state.is_playing,
          }
          setSmoothPos(state.position_secs)
        }
      } catch {
        // Ignore transient errors
      }
    }
    void poll()
    const pollMs =
      expanded || (showQuickPanel && effectiveQuickId === 'music') ? 1500 : 3000
    const id = setInterval(() => void poll(), pollMs)
    return () => {
      active = false
      clearInterval(id)
    }
  }, [settings.showMusicHud, expanded, showQuickPanel, effectiveQuickId, hasSyncedLyrics])

  const needsSmoothProgress =
    settings.showMusicHud &&
    media.is_playing &&
    ((expanded && activePageId === 'music') ||
      (showQuickPanel && effectiveQuickId === 'music') ||
      (hudVisible && hasSyncedLyrics))

  useEffect(() => {
    if (!media.is_playing || (!hudVisible && lyricsState.syncedLines.length === 0)) return
    const sync = lastSyncRef.current
    const elapsed = sync.playing ? Math.max(0, (Date.now() - sync.at) / 1000) : 0
    const est = sync.pos + elapsed
    setSmoothPos(media.duration_secs > 0 ? Math.min(est, media.duration_secs) : est)
  }, [hudVisible, lyricsState.syncedLines.length, media.is_playing, media.duration_secs])

  useEffect(() => {
    if (!needsSmoothProgress) return
    const id = setInterval(() => {
      const elapsed = (Date.now() - lastSyncRef.current.at) / 1000
      const next = lastSyncRef.current.pos + elapsed
      setSmoothPos(media.duration_secs > 0 ? Math.min(next, media.duration_secs) : next)
    }, expanded || showQuickPanel ? 250 : 450)
    return () => clearInterval(id)
  }, [needsSmoothProgress, media.duration_secs, expanded, showQuickPanel])

  const goToPage = useCallback(
    (nextIndex: number, instant = false) => {
      const clamped = Math.max(0, Math.min(visiblePages.length - 1, nextIndex))
      const nextId = visiblePages[clamped]?.id ?? visiblePages[0]?.id ?? 'clock'
      setActivePageId(nextId)
      const targetX = -clamped * STRIDE
      if (instant) {
        trackX.set(targetX)
      } else {
        animate(trackX, targetX, PAGE_SPRING)
      }
    },
    [trackX, visiblePages],
  )

  const goToPageId = useCallback(
    (id: PageId, instant = false) => {
      const idx = visiblePages.findIndex((p) => p.id === id)
      goToPage(idx >= 0 ? idx : 0, instant)
    },
    [visiblePages, goToPage],
  )
  const goToPageIdRef = useRef(goToPageId)
  goToPageIdRef.current = goToPageId

  const loadShelfItems = useCallback(async () => {
    try {
      const items = await invoke<ShelfItem[]>('get_shelf_items')
      setShelfItems(items)
    } catch {
      // Ignore
    }
  }, [])

  useEffect(() => {
    const startTimer = window.setTimeout(() => void loadShelfItems(), 600)
    return () => window.clearTimeout(startTimer)
  }, [loadShelfItems])

  useEffect(() => {
    if (expanded && activePageId === 'shelf') {
      void loadShelfItems()
    }
  }, [expanded, activePageId, loadShelfItems])

  const handleAddShelfPaths = useCallback(async (paths: string[]) => {
    if (paths.length === 0) return
    try {
      const next = await invoke<ShelfItem[]>('add_shelf_paths', { paths })
      setShelfItems(next)
    } catch {
      // Ignore
    }
  }, [])

  const handleRemoveShelfItem = useCallback((id: string) => {
    void invoke<ShelfItem[]>('remove_shelf_item', { id })
      .then((next) => setShelfItems(next))
      .catch(() => {})
  }, [])

  const handleClearShelfItems = useCallback(() => {
    void invoke<ShelfItem[]>('clear_shelf_items')
      .then((next) => setShelfItems(next))
      .catch(() => {})
  }, [])

  const toggleExpand = useCallback(
    (next: boolean, targetPage?: PageId) => {
      clearHoverExpandTimer()
      if (next) {
        expandedAtRef.current = Date.now()
        dismissNotification()
        setQuickPanel(false)
        if (targetPage) {
          goToPageId(targetPage, true)
        }
        void invoke('set_overlay_expanded', { expanded: true }).catch(() => {})
        setExpanded(true)
      } else {
        manualCloseAtRef.current = Date.now()
        setSettingsOpen(false)
        setExpanded(false)
        void invoke('set_overlay_expanded', { expanded: false }).catch(() => {})
      }
    },
    [goToPageId, dismissNotification, setQuickPanel, clearHoverExpandTimer],
  )

  const handleOpenShelfItem = useCallback(
    (item: ShelfItem) => {
      void invoke('open_shelf_item', { path: item.path })
        .then(() => {
          if (settings.closeOnOutsideClick) {
            toggleExpand(false)
          }
        })
        .catch(() => {
          void loadShelfItems()
        })
    },
    [settings.closeOnOutsideClick, toggleExpand, loadShelfItems],
  )

  const handleRevealShelfItem = useCallback(
    (item: ShelfItem) => {
      void invoke('reveal_shelf_item', { path: item.path })
        .then(() => {
          if (settings.closeOnOutsideClick) {
            toggleExpand(false)
          }
        })
        .catch(() => {})
    },
    [settings.closeOnOutsideClick, toggleExpand],
  )

  useEffect(() => {
    const unlistenPromise = getCurrentWebview().onDragDropEvent((event) => {
      if (outboundDragRef.current) return
      const ev = event.payload
      if (ev.type === 'enter') {
        setFileDragOver(true)
      } else if (ev.type === 'leave') {
        setFileDragOver(false)
      } else if (ev.type === 'drop') {
        setFileDragOver(false)
        const paths = ev.paths ?? []
        if (paths.length === 0) return
        void invoke<ShelfItem[]>('add_shelf_paths', { paths })
          .then((next) => {
            setShelfItems(next)
            if (!expandedRef.current) {
              if (shelfToastTimerRef.current) {
                window.clearTimeout(shelfToastTimerRef.current)
              }
              setShelfToast(
                paths.length === 1
                  ? '+1 guardado en Archivos'
                  : `+${paths.length} guardados en Archivos`,
              )
              shelfToastTimerRef.current = window.setTimeout(() => {
                setShelfToast(null)
                shelfToastTimerRef.current = null
              }, 2200)
            } else if (
              activePageIdRef.current !== 'shelf' &&
              visiblePagesRef.current.some((p) => p.id === 'shelf')
            ) {
              goToPageIdRef.current('shelf')
            }
          })
          .catch(() => {})
      }
    })
    return () => {
      void unlistenPromise.then((u) => u())
      if (shelfToastTimerRef.current) {
        window.clearTimeout(shelfToastTimerRef.current)
      }
    }
  }, [])

  const quickPagesRef = useRef<QuickPageId[]>(quickPages)
  quickPagesRef.current = quickPages
  const showCallInPillRef = useRef<boolean>(showCallInPill)
  showCallInPillRef.current = showCallInPill
  const showMusicInPillRef = useRef<boolean>(showMusicInPill)
  showMusicInPillRef.current = showMusicInPill
  const setQuickPanelRef = useRef(setQuickPanel)
  setQuickPanelRef.current = setQuickPanel
  const toggleExpandRef = useRef(toggleExpand)
  toggleExpandRef.current = toggleExpand

  // Auto-open medium Quick Panel (or full panel if none) after hovering over the small pill for 0.5s
  useEffect(() => {
    if (!settings.hoverAutoExpand) {
      clearHoverExpandTimer()
      hoverExpandBlockedUntilLeaveRef.current = false
      return
    }

    const unlistenPromise = listen<boolean>('pill-hover', (ev) => {
      if (!ev.payload) {
        clearHoverExpandTimer()
        hoverExpandBlockedUntilLeaveRef.current = false
        return
      }

      if (Date.now() - manualCloseAtRef.current < 350) {
        hoverExpandBlockedUntilLeaveRef.current = true
        return
      }
      if (hoverExpandBlockedUntilLeaveRef.current) return

      clearHoverExpandTimer()
      setHoverExpandCharging(true)
      hoverExpandTimerRef.current = window.setTimeout(() => {
        hoverExpandTimerRef.current = null
        setHoverExpandCharging(false)
        const pages = quickPagesRef.current
        if (pages.length > 0) {
          const target = showCallInPillRef.current
            ? 'call'
            : showMusicInPillRef.current
              ? 'music'
              : pages[0]
          setQuickPanelRef.current(true, target)
        } else {
          toggleExpandRef.current(true)
        }
      }, 500)
    })

    return () => {
      clearHoverExpandTimer()
      void unlistenPromise.then((u) => u())
    }
  }, [settings.hoverAutoExpand, clearHoverExpandTimer])

  useEffect(() => {
    if (expanded || showIncomingCall || showQuickPanel || showNotifBanner || !hudVisible) {
      clearHoverExpandTimer()
    }
  }, [expanded, showIncomingCall, showQuickPanel, showNotifBanner, hudVisible, clearHoverExpandTimer])

  // Collapse when clicking outside (window loses OS focus)
  useEffect(() => {
    if ((!expanded && !showQuickPanel) || !settings.closeOnOutsideClick) return

    const handleBlur = () => {
      if (captureGuardRef.current) return
      if (Date.now() - expandedAtRef.current < 180) return
      if (expanded) toggleExpand(false)
      if (showQuickPanel) setQuickPanel(false)
    }

    window.addEventListener('blur', handleBlur)
    const unlistenPromise = listen('overlay-blur', handleBlur)

    return () => {
      window.removeEventListener('blur', handleBlur)
      void unlistenPromise.then((u) => u())
    }
  }, [expanded, showQuickPanel, settings.closeOnOutsideClick, toggleExpand, setQuickPanel])

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (!expanded && !showQuickPanel) return
      const tag = (e.target as HTMLElement | null)?.tagName
      const isTyping = tag === 'TEXTAREA' || tag === 'INPUT'
      if (e.key === 'Escape') {
        if (settingsOpen) {
          setSettingsOpen(false)
        } else if (expanded) {
          toggleExpand(false)
        } else if (showQuickPanel) {
          setQuickPanel(false)
        }
      } else if (
        expanded &&
        !isTyping &&
        !settingsOpen &&
        visiblePages.length > 1 &&
        e.key === 'ArrowRight'
      ) {
        goToPage((pageIndex + 1) % visiblePages.length)
      } else if (
        expanded &&
        !isTyping &&
        !settingsOpen &&
        visiblePages.length > 1 &&
        e.key === 'ArrowLeft'
      ) {
        goToPage((pageIndex - 1 + visiblePages.length) % visiblePages.length)
      } else if (showQuickPanel && quickPages.length > 1 && e.key === 'ArrowRight') {
        goToQuickPage((quickIndex + 1) % quickPages.length)
      } else if (showQuickPanel && quickPages.length > 1 && e.key === 'ArrowLeft') {
        goToQuickPage((quickIndex - 1 + quickPages.length) % quickPages.length)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [
    expanded,
    showQuickPanel,
    settingsOpen,
    pageIndex,
    visiblePages.length,
    quickIndex,
    quickPages.length,
    goToPage,
    goToQuickPage,
    toggleExpand,
    setQuickPanel,
  ])

  const handleQuickDragEnd = (_: MouseEvent | TouchEvent | PointerEvent, info: PanInfo) => {
    if (quickPages.length <= 1) return
    const projected = quickTrackX.get() + info.velocity.x * 0.16
    const targetIdx = Math.round(-projected / QUICK_STRIDE)
    goToQuickPage(targetIdx)
  }

  const handleQuickWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (quickPages.length <= 1) return
    const isHorizontal = Math.abs(e.deltaX) > Math.abs(e.deltaY)
    const delta = isHorizontal ? e.deltaX : e.deltaY
    if (Math.abs(delta) < 12) return

    const nowMs = Date.now()
    if (nowMs - quickWheelLockRef.current < 260) return
    quickWheelLockRef.current = nowMs

    const dir = delta > 0 ? 1 : -1
    const nextIdx = quickIndex + dir
    if (nextIdx < 0 || nextIdx >= quickPages.length) {
      const base = -quickIndex * QUICK_STRIDE
      animate(quickTrackX, base - dir * 22, {
        type: 'spring',
        stiffness: 500,
        damping: 22,
        onComplete: () => {
          animate(quickTrackX, base, { type: 'spring', stiffness: 320, damping: 18 })
        },
      })
      return
    }

    const nextId = quickPages[nextIdx]
    setActiveQuickId(nextId)
    animate(quickTrackX, -nextIdx * QUICK_STRIDE, {
      type: 'spring',
      stiffness: 255,
      damping: 19,
      mass: 0.9,
      velocity: -dir * 420,
    })
  }

  const handleDragEnd = (_: MouseEvent | TouchEvent | PointerEvent, info: PanInfo) => {
    const projected = trackX.get() + info.velocity.x * 0.16
    const targetIdx = Math.round(-projected / STRIDE)
    goToPage(targetIdx)
  }

  const handleWheel = (e: React.WheelEvent<HTMLDivElement>) => {
    if (settingsOpen) return

    // If the user is scrolling inside a scrollable area (lyrics, chat messages, agenda)
    // and that area actually has vertical scroll available in the wheel direction, let it scroll.
    const isHorizontal = Math.abs(e.deltaX) > Math.abs(e.deltaY)
    if (!isHorizontal && !e.shiftKey) {
      const target = e.target as HTMLElement | null
      const scrollable = target?.closest('.nusa-scroll') as HTMLElement | null
      if (scrollable && scrollable.scrollHeight > scrollable.clientHeight + 2) {
        const atTop = scrollable.scrollTop <= 1
        const atBottom =
          scrollable.scrollTop + scrollable.clientHeight >= scrollable.scrollHeight - 1
        if ((e.deltaY < 0 && !atTop) || (e.deltaY > 0 && !atBottom)) {
          return
        }
      }
    }

    const delta = isHorizontal ? e.deltaX : e.deltaY
    if (Math.abs(delta) < 12) return

    const nowMs = Date.now()
    if (nowMs - wheelLockRef.current < 260) return
    wheelLockRef.current = nowMs

    const dir = delta > 0 ? 1 : -1
    const nextIdx = pageIndex + dir

    if (nextIdx < 0 || nextIdx >= visiblePages.length) {
      // Elastic rubber-band bump at edges so the wheel feels physically tactile
      const base = -pageIndex * STRIDE
      animate(trackX, base - dir * 28, {
        type: 'spring',
        stiffness: 500,
        damping: 22,
        onComplete: () => {
          animate(trackX, base, { type: 'spring', stiffness: 320, damping: 18 })
        },
      })
      return
    }

    const nextId = visiblePages[nextIdx]?.id ?? visiblePages[0]?.id ?? 'clock'
    setActivePageId(nextId)
    animate(trackX, -nextIdx * STRIDE, {
      type: 'spring',
      stiffness: 255,
      damping: 19,
      mass: 0.9,
      velocity: -dir * 460,
    })
  }

  const mouseMoveRafRef = useRef<number | null>(null)
  const onMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    const clientX = e.clientX
    const clientY = e.clientY
    if (mouseMoveRafRef.current !== null) return
    mouseMoveRafRef.current = window.requestAnimationFrame(() => {
      mouseMoveRafRef.current = null
      const el = cardRef.current
      if (!el) return
      const rect = el.getBoundingClientRect()
      el.style.setProperty('--mx', `${Math.round(clientX - rect.left)}px`)
      el.style.setProperty('--my', `${Math.round(clientY - rect.top)}px`)
    })
  }

  const shortTime = now.toLocaleTimeString('es-ES', {
    hour: '2-digit',
    minute: '2-digit',
    hour12: !settings.use24Hour,
  })

  return (
    <div className="flex h-full w-full items-start justify-center pt-0">
      <motion.div
        ref={cardRef}
        initial={false}
        animate={{
          width: expanded ? CARD_W : collapsedW,
          height: expanded ? CARD_H : collapsedH,
          y: hudVisible || expanded || showIncomingCall || showNotifBanner || showQuickPanel ? 0 : -64,
          opacity: outboundDragging
            ? 0.24
            : hudVisible || expanded || showIncomingCall || showNotifBanner || showQuickPanel
              ? 1
              : 0,
          borderTopLeftRadius: 0,
          borderTopRightRadius: 0,
          borderBottomLeftRadius: expanded
            ? 32
            : showIncomingCall || showQuickPanel
              ? 28
              : showNotifBanner
                ? 26
                : 22,
          borderBottomRightRadius: expanded
            ? 32
            : showIncomingCall || showQuickPanel
              ? 28
              : showNotifBanner
                ? 26
                : 22,
        }}
        transition={jellyTransition}
        whileHover={
          hudVisible && !expanded && !showIncomingCall && !showNotifBanner && !showQuickPanel
            ? { height: PILL_H + 4, width: collapsedW + 8 }
            : undefined
        }
        whileTap={
          !expanded && !showIncomingCall && !showQuickPanel
            ? { scaleX: 1.025, scaleY: 0.92 }
            : undefined
        }
        onMouseMove={onMouseMove}
        onClick={
          !expanded && !showIncomingCall && !showQuickPanel
            ? () => {
                clearHoverExpandTimer()
                if (shelfToast) {
                  if (shelfToastTimerRef.current) {
                    window.clearTimeout(shelfToastTimerRef.current)
                    shelfToastTimerRef.current = null
                  }
                  setShelfToast(null)
                  toggleExpand(true, 'shelf')
                  return
                }
                if (showNotifBanner && activeNotif) {
                  const notif = activeNotif
                  dismissNotification()
                  setNotifHistory((prev) =>
                    prev.map((n) => (n.id === notif.id ? { ...n, unread: false } : n)),
                  )
                  void invoke('open_notification_app', {
                    appName: notif.app,
                    appId: notif.app_id ?? null,
                  }).catch(() => {})
                  return
                }
                if (showCallInPill) {
                  setQuickPanel(true, 'call')
                  return
                }
                if (showMusicInPill && !agyStreaming && !upcomingEvent) {
                  setQuickPanel(true, 'music')
                  return
                }
                const desiredTarget: PageId | undefined =
                  agyStreaming
                    ? 'chat'
                    : upcomingEvent
                      ? 'clock'
                      : activePageId === 'clock' &&
                          settings.showMusicHud &&
                          settings.autoOpenMusic &&
                          media.has_session
                        ? 'music'
                        : undefined
                const target =
                  desiredTarget && visiblePages.some((p) => p.id === desiredTarget)
                    ? desiredTarget
                    : undefined
                toggleExpand(true, target)
              }
            : undefined
        }
        className={`optical-glass group relative overflow-clip text-white ${
          !expanded && !showIncomingCall && !showQuickPanel ? 'pill-sheen cursor-pointer' : ''
        }`}
        style={{ transformOrigin: 'top center' }}
      >
        {/* Content-driven ambient album tint (only composited when visible & active) */}
        {settings.showMusicHud &&
          (expanded ||
            (showQuickPanel && effectiveQuickId === 'music') ||
            (!showQuickPanel && hudVisible && showMusicInPill && media.is_playing)) &&
          media.has_session &&
          media.thumbnail &&
          settings.albumTint > 0 && (
            <img
              src={media.thumbnail}
              alt=""
              style={{ opacity: settings.albumTint / 100 }}
              className="pointer-events-none absolute inset-0 h-full w-full scale-125 object-cover blur-2xl saturate-150 transition-opacity duration-700"
            />
          )}
        <div className="glass-grain" />
        <div className="glass-glow" />

        {/* ---- Collapsed Optical Notch HUD / Notification Banner ---- */}
        <motion.div
          animate={{ opacity: expanded ? 0 : 1, y: expanded ? -6 : 0 }}
          transition={{ duration: 0.14 }}
          style={{
            pointerEvents: expanded ? 'none' : 'auto',
          }}
          className="relative z-10 flex h-full w-full items-center justify-between gap-3 px-4"
        >
          {showIncomingCall && incomingCall ? (
            <div className="relative flex h-full w-full flex-col justify-between py-3">
              {/* Top incoming caller row */}
              <div className="flex items-center justify-between gap-3">
                <div className="flex min-w-0 items-center gap-3">
                  <div className="relative h-11 w-11 shrink-0">
                    <span className="pointer-events-none absolute -inset-1 animate-ping rounded-full bg-[#34D399]/25" />
                    {incomingCall.icon ? (
                      <img
                        src={incomingCall.icon}
                        alt={incomingCall.caller}
                        className="relative h-11 w-11 rounded-full object-cover ring-2 ring-[#34D399]/65 shadow-[0_6px_18px_rgba(0,0,0,0.45)]"
                      />
                    ) : (
                      <div
                        className="relative flex h-11 w-11 items-center justify-center rounded-full border border-white/18 ring-2 ring-[#34D399]/60 shadow-[0_6px_18px_rgba(0,0,0,0.4)]"
                        style={{
                          backgroundColor: `${getAppAccent(incomingCall.app)}28`,
                          color: getAppAccent(incomingCall.app),
                        }}
                      >
                        <AppBrandGlyph app={incomingCall.app} className="h-5 w-5" />
                      </div>
                    )}
                    <div
                      className="absolute -right-0.5 -bottom-0.5 flex h-4.5 w-4.5 items-center justify-center rounded-full border border-[#0B0C10] text-white shadow-sm"
                      style={{ backgroundColor: getAppAccent(incomingCall.app) }}
                    >
                      <AppBrandGlyph app={incomingCall.app} className="h-2.5 w-2.5" />
                    </div>
                  </div>

                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span
                        className="font-mono-chip text-[9.5px] font-semibold uppercase tracking-[0.12em]"
                        style={{ color: getAppAccent(incomingCall.app) }}
                      >
                        {incomingCall.app}
                      </span>
                      <span className="inline-flex items-center gap-1 rounded-full border border-[#34D399]/35 bg-[#34D399]/16 px-1.5 py-0.5 font-mono-chip text-[9px] font-medium text-[#34D399]">
                        <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#34D399]" />
                        {incomingCall.is_video ? 'Videollamada' : 'Llamada entrante'}
                      </span>
                    </div>
                    <div className="font-display mt-0.5 truncate text-[15px] font-semibold tracking-tight text-white">
                      {incomingCall.caller || incomingCall.app}
                    </div>
                    {incomingCall.subtitle &&
                      incomingCall.subtitle.toLowerCase() !==
                        incomingCall.caller.toLowerCase() && (
                        <div className="truncate text-[11px] text-[#A1A6B3]">
                          {incomingCall.subtitle}
                        </div>
                      )}
                  </div>
                </div>

                <button
                  type="button"
                  onClick={(e) => {
                    e.stopPropagation()
                    dismissIncomingCall(12000)
                  }}
                  className="flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                  title="Ocultar aviso"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>

              {/* Tactile Decline & Answer Controls */}
              <div className="grid grid-cols-2 gap-2.5">
                <motion.button
                  whileTap={{ scale: 0.94 }}
                  type="button"
                  disabled={incomingCallBusy !== null}
                  onClick={(e) => void handleRespondIncomingCall(e, 'decline')}
                  className="flex h-10 cursor-pointer items-center justify-center gap-2 rounded-2xl border border-red-400/35 bg-red-500/20 text-xs font-semibold text-red-100 transition hover:bg-red-500/32 disabled:opacity-50"
                >
                  <PhoneOff className="h-4 w-4" />
                  <span>{incomingCallBusy === 'decline' ? 'Colgando...' : 'Colgar'}</span>
                </motion.button>

                <motion.button
                  whileHover={{ scale: 1.015 }}
                  whileTap={{ scale: 0.94 }}
                  type="button"
                  disabled={incomingCallBusy !== null}
                  onClick={(e) => void handleRespondIncomingCall(e, 'accept')}
                  className="flex h-10 cursor-pointer items-center justify-center gap-2 rounded-2xl border border-[#34D399]/55 bg-[#34D399] text-xs font-semibold text-[#06140D] shadow-[0_6px_22px_rgba(52,211,153,0.34)] transition hover:bg-[#4AE3A8] disabled:opacity-50"
                >
                  {incomingCall.is_video ? (
                    <Video className="h-4 w-4" />
                  ) : (
                    <Phone className="h-4 w-4" />
                  )}
                  <span>{incomingCallBusy === 'accept' ? 'Cogiendo...' : 'Coger'}</span>
                </motion.button>
              </div>
            </div>
          ) : showQuickPanel ? (
            <div
              onWheel={handleQuickWheel}
              className="flex h-full w-full flex-col justify-between pt-3 pb-2.5"
            >
              <div className="relative min-h-0 flex-1 overflow-clip">
                <motion.div
                  drag={quickPages.length > 1 ? 'x' : false}
                  dragConstraints={{ left: -(quickPages.length - 1) * QUICK_STRIDE, right: 0 }}
                  dragElastic={0.18}
                  dragMomentum={false}
                  dragDirectionLock
                  onDragStart={() => quickTrackX.stop()}
                  onDragEnd={handleQuickDragEnd}
                  style={{ x: quickTrackX, gap: QUICK_PAGE_GAP }}
                  className={`flex h-full will-change-transform ${
                    quickPages.length > 1 ? 'cursor-grab active:cursor-grabbing' : ''
                  }`}
                >
                  {quickPages.map((qid, idx) => (
                    <QuickSlide key={qid} index={idx} trackX={quickTrackX}>
                      {qid === 'call' ? (
                        <div className="flex h-full w-full flex-col justify-between">
                          {/* Top call info row */}
                          <div className="flex items-center justify-between gap-2.5">
                            <div className="flex min-w-0 items-center gap-2.5">
                              <div
                                className="flex h-10 w-10 shrink-0 items-center justify-center rounded-[13px] border border-white/15 shadow-[0_6px_16px_rgba(0,0,0,0.35)]"
                                style={{
                                  backgroundColor: `${getAppAccent(callState.app)}24`,
                                  color: getAppAccent(callState.app),
                                }}
                              >
                                <AppBrandGlyph app={callState.app} className="h-[18px] w-[18px]" />
                              </div>
                              <div className="min-w-0">
                                <div className="flex items-center gap-2">
                                  <span className="font-display truncate text-[13.5px] font-semibold tracking-tight text-white">
                                    {discordVoice.channel_name || callState.app || 'Discord'}
                                  </span>
                                  <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-[#34D399]/30 bg-[#34D399]/14 px-2 py-0.5 font-mono-chip text-[10px] font-medium tabular-nums text-[#34D399]">
                                    <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#34D399]" />
                                    {formatCallDuration(callState.started_at_ms, now.getTime())}
                                  </span>
                                </div>
                                <div className="mt-0.5 flex items-center gap-2 text-[10.5px] text-white/50">
                                  <span>
                                    {effectiveMicMuted ? 'Micro silenciado' : 'Micro activo'}
                                  </span>
                                  <span>·</span>
                                  <span className="flex items-center gap-1">
                                    {callState.camera_active ? (
                                      <>
                                        <Video className="h-2.5 w-2.5 text-[#34D399]" />
                                        Cámara activa
                                      </>
                                    ) : (
                                      <>
                                        <VideoOff className="h-2.5 w-2.5 text-white/35" />
                                        Sin cámara
                                      </>
                                    )}
                                  </span>
                                </div>
                              </div>
                            </div>

                            <div className="flex shrink-0 items-center gap-1">
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation()
                                  toggleExpand(true)
                                }}
                                className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                title="Abrir panel completo"
                              >
                                <ChevronDown className="h-3.5 w-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation()
                                  setQuickPanel(false)
                                }}
                                className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                title="Contraer"
                              >
                                <X className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          </div>

                          {/* Discord Voice Participants Avatars */}
                          {hasDiscordAvatars && (
                            <div className="nusa-scroll flex items-center gap-2 overflow-x-auto py-1">
                              {discordVoice.participants.map((p) => (
                                <div
                                  key={p.id}
                                  className="relative flex shrink-0 items-center gap-1.5 rounded-full border border-white/10 bg-white/[0.06] py-0.5 pr-2.5 pl-0.5"
                                  title={p.username}
                                >
                                  <img
                                    src={p.avatar_url}
                                    alt={p.username}
                                    className="h-6 w-6 rounded-full object-cover ring-1 ring-white/20"
                                  />
                                  <span className="max-w-[72px] truncate text-[10.5px] font-medium text-white/85">
                                    {p.username}
                                  </span>
                                  {p.deafened ? (
                                    <HeadphoneOff className="h-2.5 w-2.5 text-red-400" />
                                  ) : p.muted ? (
                                    <MicOff className="h-2.5 w-2.5 text-red-400" />
                                  ) : null}
                                </div>
                              ))}
                            </div>
                          )}

                          {/* Action Controls Row */}
                          <div className="grid grid-cols-3 gap-2">
                            <motion.button
                              whileTap={{ scale: 0.94 }}
                              type="button"
                              onClick={(e) => void handleToggleMic(e)}
                              className={`flex h-9 cursor-pointer items-center justify-center gap-1.5 rounded-xl border text-[11px] font-medium transition ${
                                effectiveMicMuted
                                  ? 'border-red-400/35 bg-red-500/20 text-red-200'
                                  : 'border-white/12 bg-white/[0.07] text-white/90 hover:bg-white/14'
                              }`}
                            >
                              {effectiveMicMuted ? (
                                <MicOff className="h-3.5 w-3.5" />
                              ) : (
                                <Mic className="h-3.5 w-3.5" />
                              )}
                              <span>{effectiveMicMuted ? 'Activar' : 'Silenciar'}</span>
                            </motion.button>

                            <motion.button
                              whileTap={{ scale: 0.94 }}
                              type="button"
                              onClick={(e) => void handleToggleDeafen(e)}
                              className={`flex h-9 cursor-pointer items-center justify-center gap-1.5 rounded-xl border text-[11px] font-medium transition ${
                                effectiveDeafened
                                  ? 'border-red-400/35 bg-red-500/20 text-red-200'
                                  : 'border-white/12 bg-white/[0.07] text-white/90 hover:bg-white/14'
                              }`}
                            >
                              {effectiveDeafened ? (
                                <HeadphoneOff className="h-3.5 w-3.5" />
                              ) : (
                                <Headphones className="h-3.5 w-3.5" />
                              )}
                              <span>{effectiveDeafened ? 'Oír' : 'Ensordecer'}</span>
                            </motion.button>

                            <motion.button
                              whileTap={{ scale: 0.94 }}
                              type="button"
                              onClick={(e) => void handleFocusCall(e)}
                              className="flex h-9 cursor-pointer items-center justify-center gap-1.5 rounded-xl border border-white/12 bg-white/[0.07] text-[11px] font-medium text-white/90 transition hover:bg-white/14"
                            >
                              <ExternalLink className="h-3.5 w-3.5" />
                              <span>Ir a {callState.app || 'Discord'}</span>
                            </motion.button>
                          </div>
                        </div>
                      ) : qid === 'music' ? (
                        <div className="flex h-full w-full flex-col justify-between">
                          {/* Header row */}
                          <div className="flex items-center justify-between gap-2.5">
                            <div className="flex min-w-0 items-center gap-3">
                              <motion.div
                                animate={{ scale: media.is_playing ? 1 : 0.93 }}
                                transition={{ type: 'spring', stiffness: 320, damping: 18 }}
                                className="flex h-12 w-12 shrink-0 items-center justify-center overflow-hidden rounded-[14px] border border-white/22 bg-black/45 shadow-[0_8px_22px_rgba(0,0,0,0.45)]"
                              >
                                {media.thumbnail ? (
                                  <img
                                    src={media.thumbnail}
                                    alt={media.title}
                                    className="h-full w-full object-cover"
                                  />
                                ) : (
                                  <Disc3
                                    className={`h-5 w-5 text-white/65 ${
                                      media.is_playing ? 'animate-spin' : ''
                                    }`}
                                  />
                                )}
                              </motion.div>
                              <div className="min-w-0">
                                <div className="flex items-center gap-2">
                                  <span className="font-display truncate text-[14.5px] font-semibold tracking-tight text-white">
                                    {media.title || 'Sin título'}
                                  </span>
                                  {media.is_playing ? (
                                    <div className="flex h-2.5 shrink-0 items-end gap-[2px]">
                                      <span className="animate-eq-1 h-full w-[2px] origin-bottom rounded-full bg-[#34D399]" />
                                      <span className="animate-eq-2 h-full w-[2px] origin-bottom rounded-full bg-[#34D399]/75" />
                                      <span className="animate-eq-3 h-full w-[2px] origin-bottom rounded-full bg-[#34D399]" />
                                    </div>
                                  ) : (
                                    <span className="font-mono-chip shrink-0 rounded-md border border-white/10 bg-white/[0.06] px-1.5 py-[1px] text-[9px] text-white/50">
                                      Pausado
                                    </span>
                                  )}
                                </div>
                                <div className="mt-0.5 truncate text-[11.5px] text-white/60">
                                  {media.artist || 'Artista desconocido'}
                                </div>
                              </div>
                            </div>

                            <div className="flex shrink-0 items-center gap-1">
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation()
                                  toggleExpand(true, 'music')
                                }}
                                className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                title="Abrir panel completo de música y letras"
                              >
                                <ChevronDown className="h-3.5 w-3.5" />
                              </button>
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation()
                                  setQuickPanel(false)
                                }}
                                className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                title="Contraer"
                              >
                                <X className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          </div>

                          {/* 2-line Optical Glass Synced Lyrics Stage + Interactive Scrubber */}
                          <div className="space-y-1.5">
                            {showMusicPanelLyric && (
                              <button
                                type="button"
                                onClick={(e) => {
                                  e.stopPropagation()
                                  toggleExpand(true, 'music')
                                }}
                                title="Ver letra completa"
                                className="relative flex h-[64px] w-full cursor-pointer flex-col items-center justify-center overflow-hidden rounded-2xl border border-white/[0.1] bg-black/28 px-3.5 py-2 text-center shadow-[inset_0_1px_0_rgba(255,255,255,0.08)] backdrop-blur-md transition hover:border-white/20 hover:bg-black/36"
                              >
                                <AnimatePresence initial={false}>
                                  <motion.div
                                    key={`${lyricsState.activeIndex}-${lyricsState.currentLine ?? 'intro'}`}
                                    initial={{ opacity: 0, y: 22 }}
                                    animate={{ opacity: 1, y: 0 }}
                                    exit={{ opacity: 0, y: -22 }}
                                    transition={{ type: 'spring', stiffness: 340, damping: 28 }}
                                    className="absolute inset-x-3.5 flex flex-col items-center justify-center gap-0.5"
                                  >
                                    <span
                                      className={`font-display line-clamp-2 w-full text-[13px] font-semibold leading-tight tracking-tight ${
                                        lyricsState.currentLine
                                          ? 'text-white drop-shadow-[0_0_12px_rgba(255,255,255,0.28)]'
                                          : 'text-white/45'
                                      }`}
                                    >
                                      {lyricsState.currentLine || '♪ ...'}
                                    </span>
                                    {previewNextLyric && (
                                      <span className="w-full truncate text-[11px] font-normal text-white/42">
                                        {previewNextLyric}
                                      </span>
                                    )}
                                  </motion.div>
                                </AnimatePresence>
                              </button>
                            )}

                            <MediaScrubber
                              positionSecs={smoothPos}
                              durationSecs={media.duration_secs}
                              onSeek={handleMediaSeek}
                            />
                          </div>

                          {/* Tactile Transport Controls */}
                          <div className="flex items-center justify-center gap-2.5">
                            <motion.button
                              whileTap={{ scale: 0.9 }}
                              type="button"
                              onClick={(e) => void handleMediaControl(e, 'previous')}
                              className="flex h-9 w-11 cursor-pointer items-center justify-center rounded-full border border-white/12 bg-white/[0.07] text-white/85 transition hover:bg-white/15 hover:text-white"
                              title="Anterior"
                            >
                              <SkipBack className="h-4 w-4" />
                            </motion.button>

                            <motion.button
                              whileHover={{ scale: 1.03 }}
                              whileTap={{ scale: 0.93 }}
                              type="button"
                              onClick={(e) => void handleMediaControl(e, 'play_pause')}
                              className={`flex h-9 max-w-[168px] flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-full border text-[11.5px] font-semibold transition ${
                                media.is_playing
                                  ? 'border-white/30 bg-white text-[#0B0C10] shadow-[0_4px_16px_rgba(255,255,255,0.24)] hover:bg-white/90'
                                  : 'border-white/15 bg-white/[0.14] text-white hover:bg-white/22'
                              }`}
                            >
                              {media.is_playing ? (
                                <>
                                  <Pause className="h-3.5 w-3.5 fill-current" />
                                  <span>Pausar</span>
                                </>
                              ) : (
                                <>
                                  <Play className="h-3.5 w-3.5 fill-current" />
                                  <span>Reproducir</span>
                                </>
                              )}
                            </motion.button>

                            <motion.button
                              whileTap={{ scale: 0.9 }}
                              type="button"
                              onClick={(e) => void handleMediaControl(e, 'next')}
                              className="flex h-9 w-11 cursor-pointer items-center justify-center rounded-full border border-white/12 bg-white/[0.07] text-white/85 transition hover:bg-white/15 hover:text-white"
                              title="Siguiente"
                            >
                              <SkipForward className="h-4 w-4" />
                            </motion.button>
                          </div>
                        </div>
                      ) : (
                        <div className="flex h-full w-full flex-col justify-between">
                          {timer.status === 'finished' ? (
                            <>
                              <div className="flex items-center justify-between gap-2.5">
                                <div className="flex min-w-0 items-center gap-2.5">
                                  <div className="flex h-10 w-10 shrink-0 animate-pulse items-center justify-center rounded-[13px] border border-red-400/40 bg-red-500/20 text-red-300 shadow-[0_6px_16px_rgba(239,68,68,0.25)]">
                                    <BellRing className="h-[18px] w-[18px]" />
                                  </div>
                                  <div className="min-w-0">
                                    <div className="font-display truncate text-[13.5px] font-semibold tracking-tight text-white">
                                      Temporizador terminado
                                    </div>
                                    <div className="mt-0.5 truncate text-[11px] text-red-200/80">
                                      {timer.label}
                                    </div>
                                  </div>
                                </div>
                                <span className="font-mono-chip shrink-0 text-sm font-semibold tabular-nums text-red-300">
                                  00:00
                                </span>
                              </div>

                              <div className="flex items-center gap-2">
                                <motion.button
                                  whileTap={{ scale: 0.94 }}
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation()
                                    timer.stop()
                                    setQuickPanel(false)
                                  }}
                                  className="flex h-9 flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-full border border-red-400/40 bg-red-500 text-xs font-semibold text-white shadow-[0_4px_16px_rgba(239,68,68,0.38)] transition hover:bg-red-400"
                                >
                                  <Square className="h-3.5 w-3.5 fill-current" />
                                  <span>Parar</span>
                                </motion.button>
                                <motion.button
                                  whileTap={{ scale: 0.94 }}
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation()
                                    timer.addSeconds(60)
                                  }}
                                  className="flex h-9 cursor-pointer items-center justify-center rounded-full border border-white/15 bg-white/[0.08] px-3.5 text-xs font-medium text-white/90 transition hover:bg-white/16"
                                >
                                  +1 min
                                </motion.button>
                              </div>
                            </>
                          ) : isTimerActive ? (
                            <>
                              <div className="flex items-center justify-between gap-2.5">
                                <div className="flex min-w-0 items-center gap-2.5">
                                  <div
                                    className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-[13px] border ${
                                      timer.status === 'paused'
                                        ? 'border-amber-400/35 bg-amber-500/18 text-amber-200'
                                        : 'border-[#34D399]/35 bg-[#34D399]/18 text-[#34D399]'
                                    }`}
                                  >
                                    <Timer className="h-[18px] w-[18px]" />
                                  </div>
                                  <div className="min-w-0">
                                    <div className="font-display truncate text-[13.5px] font-semibold tracking-tight text-white">
                                      {timer.label}
                                    </div>
                                    <div className="mt-0.5 text-[11px] text-white/55">
                                      {timer.status === 'paused' ? 'En pausa' : 'Temporizador activo'}
                                    </div>
                                  </div>
                                </div>
                                <div className="flex shrink-0 items-center gap-1.5">
                                  <span className="font-mono-chip text-base font-semibold tabular-nums text-white">
                                    {formatCountdown(timer.remainingMs)}
                                  </span>
                                  <button
                                    type="button"
                                    onClick={(e) => {
                                      e.stopPropagation()
                                      toggleExpand(true, 'timers')
                                    }}
                                    className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                    title="Abrir temporizadores"
                                  >
                                    <ChevronDown className="h-3.5 w-3.5" />
                                  </button>
                                  <button
                                    type="button"
                                    onClick={(e) => {
                                      e.stopPropagation()
                                      setQuickPanel(false)
                                    }}
                                    className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                    title="Contraer"
                                  >
                                    <X className="h-3.5 w-3.5" />
                                  </button>
                                </div>
                              </div>

                              <div className="flex items-center gap-2">
                                <motion.button
                                  whileTap={{ scale: 0.94 }}
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation()
                                    timer.togglePlayPause()
                                  }}
                                  className="flex h-9 flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-full border border-white/20 bg-white text-xs font-semibold text-[#0B0C10] transition hover:bg-white/90"
                                >
                                  {timer.status === 'running' ? (
                                    <>
                                      <Pause className="h-3.5 w-3.5 fill-current" />
                                      <span>Pausar</span>
                                    </>
                                  ) : (
                                    <>
                                      <Play className="h-3.5 w-3.5 fill-current" />
                                      <span>Reanudar</span>
                                    </>
                                  )}
                                </motion.button>
                                <motion.button
                                  whileTap={{ scale: 0.94 }}
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation()
                                    timer.stop()
                                    if (!isStopwatchActive) setQuickPanel(false)
                                  }}
                                  className="flex h-9 w-11 cursor-pointer items-center justify-center rounded-full border border-white/15 bg-white/[0.08] text-white/85 transition hover:bg-red-500/25 hover:text-red-200"
                                  title="Parar temporizador"
                                >
                                  <Square className="h-3.5 w-3.5 fill-current" />
                                </motion.button>
                              </div>
                            </>
                          ) : (
                            <>
                              <div className="flex items-center justify-between gap-2.5">
                                <div className="flex min-w-0 items-center gap-2.5">
                                  <div
                                    className={`flex h-10 w-10 shrink-0 items-center justify-center rounded-[13px] border ${
                                      timer.stopwatchStatus === 'paused'
                                        ? 'border-amber-400/35 bg-amber-500/18 text-amber-200'
                                        : 'border-[#34D399]/35 bg-[#34D399]/18 text-[#34D399]'
                                    }`}
                                  >
                                    <Timer className="h-[18px] w-[18px]" />
                                  </div>
                                  <div className="min-w-0">
                                    <div className="font-display truncate text-[13.5px] font-semibold tracking-tight text-white">
                                      Cronómetro
                                    </div>
                                    <div className="mt-0.5 text-[11px] text-white/55">
                                      {timer.stopwatchStatus === 'paused' ? 'En pausa' : 'En marcha'}
                                    </div>
                                  </div>
                                </div>
                                <div className="flex shrink-0 items-center gap-1.5">
                                  <span className="font-mono-chip text-base font-semibold tabular-nums text-white">
                                    {formatStopwatch(timer.stopwatchElapsedMs).main}
                                  </span>
                                  <button
                                    type="button"
                                    onClick={(e) => {
                                      e.stopPropagation()
                                      toggleExpand(true, 'timers')
                                    }}
                                    className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                    title="Abrir cronómetro"
                                  >
                                    <ChevronDown className="h-3.5 w-3.5" />
                                  </button>
                                  <button
                                    type="button"
                                    onClick={(e) => {
                                      e.stopPropagation()
                                      setQuickPanel(false)
                                    }}
                                    className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                                    title="Contraer"
                                  >
                                    <X className="h-3.5 w-3.5" />
                                  </button>
                                </div>
                              </div>

                              <div className="flex items-center gap-2">
                                <motion.button
                                  whileTap={{ scale: 0.94 }}
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation()
                                    timer.toggleStopwatch()
                                  }}
                                  className="flex h-9 flex-1 cursor-pointer items-center justify-center gap-1.5 rounded-full border border-white/20 bg-white text-xs font-semibold text-[#0B0C10] transition hover:bg-white/90"
                                >
                                  {timer.stopwatchStatus === 'running' ? (
                                    <>
                                      <Pause className="h-3.5 w-3.5 fill-current" />
                                      <span>Pausar</span>
                                    </>
                                  ) : (
                                    <>
                                      <Play className="h-3.5 w-3.5 fill-current" />
                                      <span>Reanudar</span>
                                    </>
                                  )}
                                </motion.button>
                                <motion.button
                                  whileTap={{ scale: 0.94 }}
                                  type="button"
                                  onClick={(e) => {
                                    e.stopPropagation()
                                    timer.resetStopwatch()
                                    setQuickPanel(false)
                                  }}
                                  className="flex h-9 w-11 cursor-pointer items-center justify-center rounded-full border border-white/15 bg-white/[0.08] text-white/85 transition hover:bg-red-500/25 hover:text-red-200"
                                  title="Reiniciar cronómetro"
                                >
                                  <RotateCcw className="h-3.5 w-3.5" />
                                </motion.button>
                              </div>
                            </>
                          )}
                        </div>
                      )}
                    </QuickSlide>
                  ))}
                </motion.div>
              </div>

              {/* Quick Pagination Dots when both Call and Music are active */}
              {quickPages.length > 1 && (
                <div className="relative mt-2 flex h-3.5 items-center justify-center gap-2">
                  <AnimatePresence>
                    {hoveredQuickDot !== null && quickPages[hoveredQuickDot] && (
                      <motion.div
                        initial={{ opacity: 0, y: 4 }}
                        animate={{ opacity: 1, y: 0 }}
                        exit={{ opacity: 0, y: 2 }}
                        transition={{ duration: 0.12 }}
                        className="pointer-events-none absolute -top-6 rounded-md border border-white/12 bg-black/75 px-2 py-0.5 font-mono-chip text-[9.5px] text-white/90 backdrop-blur-md"
                      >
                        {QUICK_LABELS[quickPages[hoveredQuickDot]]}
                      </motion.div>
                    )}
                  </AnimatePresence>

                  {quickPages.map((qid, idx) => {
                    const isActive = idx === quickIndex
                    const isLiveInactive =
                      !isActive && ((qid === 'call' && isCallActive) || (qid === 'music' && media.is_playing))
                    return (
                      <motion.button
                        key={qid}
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation()
                          goToQuickPage(idx)
                        }}
                        onMouseEnter={() => setHoveredQuickDot(idx)}
                        onMouseLeave={() => setHoveredQuickDot(null)}
                        animate={{
                          width: isActive ? 22 : 6,
                          backgroundColor: isActive
                            ? 'rgba(255, 255, 255, 0.95)'
                            : isLiveInactive
                              ? 'rgba(52, 211, 153, 0.85)'
                              : 'rgba(255, 255, 255, 0.25)',
                        }}
                        whileHover={{ scale: 1.25 }}
                        whileTap={{ scale: 0.85 }}
                        transition={{ type: 'spring', stiffness: 420, damping: 20 }}
                        className="h-1.5 cursor-pointer rounded-full"
                        aria-label={QUICK_LABELS[qid]}
                      />
                    )
                  })}
                </div>
              )}
            </div>
          ) : showNotifBanner && activeNotif ? (
            <div className="relative flex h-full w-full items-center gap-3 py-2">
              <div className="relative h-10 w-10 shrink-0">
                {activeNotif.icon ? (
                  <img
                    src={activeNotif.icon}
                    alt={activeNotif.app}
                    className="h-10 w-10 rounded-full object-cover ring-1 ring-white/25 shadow-[0_4px_12px_rgba(0,0,0,0.4)]"
                  />
                ) : (
                  <div
                    className="flex h-10 w-10 items-center justify-center rounded-2xl border border-white/15"
                    style={{
                      backgroundColor: `${getAppAccent(activeNotif.app)}24`,
                      color: getAppAccent(activeNotif.app),
                    }}
                  >
                    <AppBrandGlyph app={activeNotif.app} className="h-5 w-5" />
                  </div>
                )}
                {activeNotif.icon && (
                  <div
                    className="absolute -right-0.5 -bottom-0.5 flex h-4.5 w-4.5 items-center justify-center rounded-full border border-[#0B0C10] text-white shadow-sm"
                    style={{ backgroundColor: getAppAccent(activeNotif.app) }}
                  >
                    <AppBrandGlyph app={activeNotif.app} className="h-2.5 w-2.5" />
                  </div>
                )}
              </div>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-1.5">
                  <span
                    className="font-mono-chip text-[9.5px] uppercase tracking-[0.12em]"
                    style={{ color: getAppAccent(activeNotif.app) }}
                  >
                    {activeNotif.app}
                  </span>
                  <span className="text-[10px] text-white/35">· ahora</span>
                </div>
                <div className="font-display truncate text-xs font-semibold text-white">
                  {activeNotif.title}
                </div>
                {activeNotif.body && (
                  <div className="truncate text-[11px] text-[#A1A6B3]">{activeNotif.body}</div>
                )}
              </div>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation()
                  dismissNotification()
                }}
                className="flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-full text-white/45 transition hover:bg-white/12 hover:text-white"
                title="Descartar"
              >
                <X className="h-3.5 w-3.5" />
              </button>
              {/* Hairline 5.5s auto-dismiss bar */}
              <motion.div
                key={activeNotif.id}
                initial={{ scaleX: 1 }}
                animate={{ scaleX: 0 }}
                transition={{ duration: 5.5, ease: 'linear' }}
                style={{ transformOrigin: 'left center' }}
                className="pointer-events-none absolute right-0 bottom-0 left-0 h-[2px] rounded-full bg-white/40"
              />
            </div>
          ) : fileDragOver ? (
            <div className="flex w-full items-center justify-center gap-2 text-[#34D399]">
              <Upload className="h-3.5 w-3.5 animate-bounce" />
              <span className="font-display text-xs font-semibold tracking-tight">
                Suelta para guardar en Zenith
              </span>
            </div>
          ) : shelfToast ? (
            <div className="flex w-full items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2 text-[#34D399]">
                <FolderOpen className="h-3.5 w-3.5 shrink-0" />
                <span className="font-display truncate text-xs font-semibold text-white">
                  {shelfToast}
                </span>
              </div>
              <span className="font-mono-chip shrink-0 text-[10px] text-[#34D399]">Abrir</span>
            </div>
          ) : (
            <>
              <div className="flex shrink-0 items-center gap-2">
                {showMusicInPill && media.thumbnail ? (
                  <div className="relative h-5 w-5 shrink-0">
                    <img
                      src={media.thumbnail}
                      alt=""
                      className="h-5 w-5 rounded-[6px] object-cover ring-1 ring-white/25"
                    />
                    {doNotDisturb && (
                      <span
                        title="No molestar activo"
                        className="absolute -right-0.5 -bottom-0.5 h-2 w-2 rounded-full bg-[#F87171] ring-1 ring-[#0B0C10] shadow-[0_0_6px_rgba(248,113,113,0.9)]"
                      />
                    )}
                  </div>
                ) : (
                  <span
                    title={doNotDisturb ? 'No molestar activo' : undefined}
                    className={`h-1.5 w-1.5 rounded-full transition-colors ${
                      doNotDisturb
                        ? 'bg-[#F87171] shadow-[0_0_8px_rgba(248,113,113,0.85)]'
                        : 'bg-[#34D399] shadow-[0_0_8px_rgba(52,211,153,0.85)]'
                    }`}
                  />
                )}
                <span className="font-display text-xs font-semibold tabular-nums tracking-tight text-white">
                  {shortTime}
                </span>

                {showTimerChip && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation()
                      setQuickPanel(true, 'timers')
                    }}
                    title={
                      isTimerActive
                        ? `${timer.label} · Abrir controles`
                        : 'Cronómetro · Abrir controles'
                    }
                    className={`flex cursor-pointer items-center gap-1 rounded-full border px-1.5 py-0.5 text-[10px] font-medium transition ${
                      timer.status === 'finished'
                        ? 'animate-pulse border-red-400/45 bg-red-500/22 text-red-200 hover:bg-red-500/32'
                        : timer.status === 'paused' || (!isTimerActive && timer.stopwatchStatus === 'paused')
                          ? 'border-amber-400/35 bg-amber-500/16 text-amber-200 hover:bg-amber-500/26'
                          : 'border-[#34D399]/35 bg-[#34D399]/16 text-[#34D399] hover:bg-[#34D399]/28'
                    }`}
                  >
                    <Timer className="h-2.5 w-2.5 shrink-0" />
                    <span className="font-mono-chip tabular-nums">
                      {isTimerActive
                        ? formatCountdown(timer.remainingMs)
                        : formatStopwatch(timer.stopwatchElapsedMs).main}
                    </span>
                  </button>
                )}

                {showCompactCallChip && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation()
                      setQuickPanel(true, 'call')
                    }}
                    title={`Llamada activa (${callState.app || 'Discord'}) · Abrir controles`}
                    className="flex cursor-pointer items-center gap-1 rounded-full border border-[#34D399]/35 bg-[#34D399]/16 px-1.5 py-0.5 text-[10px] font-medium text-[#34D399] transition hover:bg-[#34D399]/28"
                  >
                    <Phone className="h-2.5 w-2.5 shrink-0" />
                  </button>
                )}

                {showCompactMusicChip && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation()
                      setQuickPanel(true, 'music')
                    }}
                    title={`${media.title || 'Música'} · Abrir controles de música`}
                    className="flex cursor-pointer items-center gap-1 rounded-full border border-white/20 bg-white/[0.08] px-1.5 py-0.5 text-[10px] font-medium text-white/85 transition hover:bg-white/18 hover:text-white"
                  >
                    <Music2 className="h-2.5 w-2.5 shrink-0" />
                  </button>
                )}

                {showHudWeather && weather && (
                  <span
                    title={`${weather.city} · ${Math.round(weather.temp_c)}°C`}
                    className="flex items-center gap-1 border-l border-white/12 pl-2 text-[11px] font-medium text-white/80"
                  >
                    <WeatherIcon
                      code={weather.weather_code}
                      isDay={weather.is_day}
                      className="h-3 w-3 text-white/75"
                    />
                    <span className="font-mono-chip tabular-nums">
                      {Math.round(weather.temp_c)}°
                    </span>
                  </span>
                )}

                {unreadNotifCount > 0 && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation()
                      toggleExpand(true, 'notifications')
                    }}
                    title={`${unreadNotifCount} ${unreadNotifCount === 1 ? 'notificación sin leer' : 'notificaciones sin leer'}`}
                    className="flex cursor-pointer items-center gap-1 rounded-full border border-[#34D399]/30 bg-[#34D399]/14 px-1.5 py-0.5 text-[10px] font-medium text-[#34D399] transition hover:bg-[#34D399]/24"
                  >
                    <Bell className="h-2.5 w-2.5 shrink-0" />
                    <span className="font-mono-chip tabular-nums">{unreadNotifCount}</span>
                  </button>
                )}

                {visibleBtDevices.length > 0 && (
                  <div className="flex items-center gap-1 border-l border-white/12 pl-2">
                    {visibleBtDevices.map((dev) => {
                      const hasBatt = typeof dev.battery === 'number'
                      const color = hasBatt ? getBatteryColor(dev.battery!) : '#34D399'
                      return (
                        <span
                          key={dev.name}
                          title={hasBatt ? `${dev.name} · ${dev.battery}%` : `${dev.name} · Conectado`}
                          className="flex items-center gap-1 rounded-full border border-white/10 bg-white/[0.06] px-1.5 py-0.5 text-[10px] font-medium text-white/90"
                        >
                          <BluetoothKindIcon kind={dev.kind} className="h-3 w-3 shrink-0 text-white/80" />
                          {hasBatt ? (
                            <span className="font-mono-chip tabular-nums" style={{ color }}>
                              {dev.battery}%
                            </span>
                          ) : (
                            <span
                              className="h-1.5 w-1.5 rounded-full"
                              style={{ backgroundColor: color }}
                            />
                          )}
                        </span>
                      )
                    })}
                  </div>
                )}
              </div>

              {showCallInPill ? (
                <div className="flex min-w-0 flex-1 items-center justify-end gap-2">
                  {hasDiscordAvatars ? (
                    <div className="flex items-center">
                      {discordVoice.participants.slice(0, 4).map((p, idx) => (
                        <img
                          key={p.id}
                          src={p.avatar_url}
                          alt={p.username}
                          title={p.username}
                          className={`h-5 w-5 rounded-full object-cover ring-2 ring-[#0B0C10] ${
                            idx > 0 ? '-ml-1.5' : ''
                          }`}
                        />
                      ))}
                      {discordVoice.participants.length > 4 && (
                        <span className="-ml-1.5 flex h-5 w-5 items-center justify-center rounded-full bg-white/15 font-mono-chip text-[9px] font-semibold text-white ring-2 ring-[#0B0C10]">
                          +{discordVoice.participants.length - 4}
                        </span>
                      )}
                    </div>
                  ) : (
                    <span className="flex items-center gap-1.5 truncate text-[11px] font-medium text-white/90">
                      <Phone className="h-3 w-3 shrink-0 text-[#34D399]" />
                      <span className="truncate">{callState.app}</span>
                    </span>
                  )}
                  <span className="font-mono-chip shrink-0 text-[11px] font-medium tabular-nums text-[#34D399]">
                    {formatCallDuration(callState.started_at_ms, now.getTime())}
                  </span>
                  {effectiveMicMuted && <MicOff className="h-3 w-3 shrink-0 text-red-400" />}
                  {effectiveDeafened && (
                    <HeadphoneOff className="h-3 w-3 shrink-0 text-red-400" />
                  )}
                  {callState.camera_active && (
                    <Video className="h-3 w-3 shrink-0 text-white/80" />
                  )}
                </div>
              ) : agyStreaming ? (
                <div className="flex min-w-0 flex-1 items-center justify-end gap-2">
                  <Sparkles className="h-3 w-3 animate-pulse text-[#34D399]" />
                  <span className="truncate text-[11px] font-medium text-white/85">
                    {agyStatus ?? 'Antigravity respondiendo...'}
                  </span>
                </div>
              ) : upcomingEvent ? (
                <div className="flex min-w-0 flex-1 items-center justify-end gap-2">
                  <CalendarClock
                    className="h-3.5 w-3.5 shrink-0"
                    style={{ color: upcomingEvent.color }}
                  />
                  <span className="truncate text-[11.5px] font-medium text-white/95">
                    {upcomingEvent.title}
                  </span>
                  <span className="font-mono-chip shrink-0 rounded-md bg-white/10 px-1.5 py-0.5 text-[10px] text-[#FBBF24]">
                    {upcomingEvent.minsUntil <= 0 ? 'ahora' : `en ${upcomingEvent.minsUntil}m`}
                  </span>
                </div>
              ) : showHudLyrics ? (
                <div className="flex min-w-0 flex-1 items-center justify-between gap-2.5 overflow-hidden">
                  <div className="relative flex h-6 min-w-0 flex-1 items-center overflow-hidden">
                    <AnimatePresence mode="wait" initial={false}>
                      <motion.span
                        key={`${lyricsState.activeIndex}-${lyricsState.currentLine}`}
                        initial={{ opacity: 0, y: 10 }}
                        animate={{ opacity: 1, y: 0 }}
                        exit={{ opacity: 0, y: -10 }}
                        transition={{ type: 'spring', stiffness: 360, damping: 26 }}
                        className="block w-full truncate text-center text-[11.5px] font-medium text-white/95"
                      >
                        {lyricsState.currentLine}
                      </motion.span>
                    </AnimatePresence>
                  </div>
                  <div className="flex h-3 shrink-0 items-end gap-[2px]">
                    <span className="animate-eq-1 h-full w-[2px] origin-bottom rounded-full bg-white/85" />
                    <span className="animate-eq-2 h-full w-[2px] origin-bottom rounded-full bg-white/65" />
                    <span className="animate-eq-3 h-full w-[2px] origin-bottom rounded-full bg-white/85" />
                  </div>
                </div>
              ) : showMusicInPill ? (
                <div className="flex min-w-0 flex-1 items-center justify-end gap-2">
                  <span className="truncate text-[11.5px] font-medium text-white/85">
                    {media.title}
                  </span>
                  {media.is_playing ? (
                    <div className="flex h-3 shrink-0 items-end gap-[2px]">
                      <span className="animate-eq-1 h-full w-[2px] origin-bottom rounded-full bg-white/85" />
                      <span className="animate-eq-2 h-full w-[2px] origin-bottom rounded-full bg-white/65" />
                      <span className="animate-eq-3 h-full w-[2px] origin-bottom rounded-full bg-white/85" />
                    </div>
                  ) : (
                    <Music2 className="h-3.5 w-3.5 shrink-0 text-white/55" />
                  )}
                </div>
              ) : (
                <div className="flex items-center gap-1.5 text-[11px] font-medium text-white/60">
                  <Sparkles className="h-3 w-3 text-white/75" />
                  <span className="font-display tracking-tight">Zenith</span>
                </div>
              )}
              {hoverExpandCharging && (
                <motion.div
                  initial={{ scaleX: 0 }}
                  animate={{ scaleX: 1 }}
                  transition={{ duration: 0.5, ease: 'linear' }}
                  style={{ transformOrigin: 'center' }}
                  className="pointer-events-none absolute right-5 bottom-0 left-5 h-[1.5px] rounded-full bg-white/45"
                />
              )}
            </>
          )}
        </motion.div>

        {/* ---- Expanded Continuous 1:1 Swipeable Carousel ---- */}
        <motion.div
          animate={{ opacity: expanded ? 1 : 0, scale: expanded ? 1 : 0.94 }}
          transition={{ duration: 0.16, delay: expanded ? 0.08 : 0 }}
          onWheel={handleWheel}
          style={{
            width: CARD_W,
            height: CARD_H,
            left: '50%',
            marginLeft: -CARD_W / 2,
            pointerEvents: expanded ? 'auto' : 'none',
            display: carouselVisible ? 'flex' : 'none',
          }}
          className="absolute top-0 z-10 flex-col px-4 pt-3 pb-3"
        >
          {/* Windows 11 Fluent 2 Top Tab Bar */}
          <div className="mb-2.5 flex items-center justify-between gap-2 border-b border-white/[0.08] pb-2">
            <div className="flex min-w-0 flex-1 items-center justify-evenly gap-1">
              {visiblePages.map((p, idx) => {
                const isActive = idx === pageIndex
                const isMusicLive =
                  settings.showMusicHud && p.id === 'music' && media.is_playing && !isActive
                const hasUnreadNotifs =
                  p.id === 'notifications' && unreadNotifCount > 0 && !isActive
                const isTimerFinished =
                  p.id === 'timers' && timer.status === 'finished' && !isActive
                const isTimerLive =
                  p.id === 'timers' &&
                  (timer.status === 'running' || timer.status === 'paused') &&
                  !isActive
                const badgeCount =
                  p.id === 'shelf' && shelfItems.length > 0
                    ? shelfItems.length
                    : p.id === 'notifications' && unreadNotifCount > 0
                      ? unreadNotifCount
                      : null

                return (
                  <motion.button
                    key={p.id}
                    type="button"
                    whileTap={{ scale: 0.96 }}
                    onClick={() => goToPage(idx)}
                    title={p.label}
                    aria-label={p.label}
                    className={`relative flex flex-1 cursor-pointer items-center justify-center gap-1 rounded-lg px-1.5 py-1.5 text-[11.5px] font-medium whitespace-nowrap transition-colors ${
                      isActive
                        ? 'bg-white/[0.08] text-white'
                        : 'text-[#a1a8b5] hover:bg-white/[0.05] hover:text-white/90'
                    }`}
                  >
                    <span
                      style={isActive ? { color: 'var(--win-accent-light)' } : undefined}
                      className="flex items-center"
                    >
                      {renderPageTabIcon(p.id)}
                    </span>
                    {badgeCount !== null && (
                      <span className="rounded-full bg-white/[0.1] px-1 text-[9.5px] font-semibold tabular-nums text-white/75">
                        {badgeCount}
                      </span>
                    )}
                    {(isMusicLive || hasUnreadNotifs || isTimerLive || isTimerFinished) && (
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          isTimerFinished ? 'bg-rose-400' : 'bg-emerald-400'
                        }`}
                      />
                    )}
                    {isActive && (
                      <motion.span
                        layoutId="zenith-active-tab-pill"
                        transition={{ type: 'spring', stiffness: 420, damping: 28 }}
                        style={{ backgroundColor: 'var(--win-accent-light)' }}
                        className="absolute right-2.5 bottom-0 left-2.5 h-[2px] rounded-full"
                      />
                    )}
                  </motion.button>
                )
              })}
            </div>

            <div className="flex shrink-0 items-center gap-0.5">
              <motion.button
                type="button"
                whileHover={{ scale: 1.08, rotate: 35 }}
                whileTap={{ scale: 0.9 }}
                onClick={() => setSettingsOpen(true)}
                className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[#a1a8b5] transition hover:bg-white/[0.08] hover:text-white"
                title="Ajustes"
                aria-label="Ajustes"
              >
                <Settings className="h-3.5 w-3.5" />
              </motion.button>
              <motion.button
                type="button"
                whileHover={{ scale: 1.08 }}
                whileTap={{ scale: 0.9 }}
                onClick={() => toggleExpand(false)}
                className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-[#a1a8b5] transition hover:bg-white/[0.08] hover:text-white"
                title="Contraer (Esc)"
                aria-label="Contraer"
              >
                <ChevronUp className="h-3.5 w-3.5" />
              </motion.button>
            </div>
          </div>

          {/* Continuous Horizontal Track with Live 3D Depth Parallax */}
          <div className="relative min-h-0 flex-1 overflow-clip">
            <motion.div
              drag={visiblePages.length > 1 ? 'x' : false}
              dragConstraints={{ left: -(visiblePages.length - 1) * STRIDE, right: 0 }}
              dragElastic={0.18}
              dragMomentum={false}
              dragDirectionLock
              onDragStart={() => trackX.stop()}
              onDragEnd={handleDragEnd}
              style={{ x: trackX, gap: PAGE_GAP }}
              className={`flex h-full will-change-transform ${
                visiblePages.length > 1 ? 'cursor-grab active:cursor-grabbing' : ''
              }`}
            >
              {visiblePages.map((p, idx) => {
                const shouldMountPage =
                  ((carouselVisible || expanded) && Math.abs(idx - pageIndex) <= 1) ||
                  (p.id === 'chat' && agyStreaming)
                return (
                <PageSlide key={p.id} index={idx} trackX={trackX}>
                  {!shouldMountPage ? null : (
                  <Suspense fallback={null}>
                  {p.id === 'clock' ? (
                    <ClockCalendarTab
                      now={now}
                      use24Hour={settings.use24Hour}
                      showSeconds={settings.showSeconds}
                      events={calendarState.events}
                      hasLinkedCalendars={settings.calendars.length > 0}
                    />
                  ) : p.id === 'shelf' ? (
                    <ShelfTab
                      items={shelfItems}
                      fileDragOver={fileDragOver}
                      onAddPaths={handleAddShelfPaths}
                      onRemove={handleRemoveShelfItem}
                      onClearAll={handleClearShelfItems}
                      onOpenItem={handleOpenShelfItem}
                      onRevealItem={handleRevealShelfItem}
                      onRefresh={() => void loadShelfItems()}
                      onPickerGuard={(open) => {
                        captureGuardRef.current = open
                      }}
                      onOutboundDragChange={(active, result) => {
                        outboundDragRef.current = active
                        captureGuardRef.current = active
                        setOutboundDragging(active)
                        if (active) {
                          setFileDragOver(false)
                        } else if (result === 'dropped' && settings.closeOnOutsideClick) {
                          toggleExpand(false)
                        }
                      }}
                    />
                  ) : p.id === 'timers' ? (
                    <TimersTab timer={timer} />
                  ) : p.id === 'music' ? (
                    <MusicLyricsTab
                      media={media}
                      smoothPos={smoothPos}
                      lyrics={lyricsState.lyrics}
                      syncedLines={lyricsState.syncedLines}
                      activeIndex={lyricsState.activeIndex}
                      loadingLyrics={lyricsState.loading}
                      offsetSecs={lyricsState.offsetSecs}
                      setOffsetSecs={lyricsState.setOffsetSecs}
                      onReloadLyrics={() => void lyricsState.reload()}
                      onSeek={handleMediaSeek}
                      isActiveView={expanded && activePageId === 'music'}
                    />
                  ) : p.id === 'chat' ? (
                    <AntigravityChatTab
                      model={settings.agyModel}
                      mediaSummary={
                        media.has_session
                          ? `${media.title}${media.artist ? ` — ${media.artist}` : ''} (${
                              media.is_playing ? 'reproduciendo' : 'en pausa'
                            })`
                          : undefined
                      }
                      timerSummary={
                        timer.status !== 'idle'
                          ? `${timer.label}: ${formatCountdown(timer.remainingMs)} (${timer.status})`
                          : undefined
                      }
                      isActiveView={expanded && activePageId === 'chat'}
                      onStreamingChange={setAgyStreaming}
                      onStatusChange={setAgyStatus}
                      onTimerAction={handleAgyTimerAction}
                      onCaptureGuard={(c) => {
                        captureGuardRef.current = c
                      }}
                    />
                  ) : p.id === 'system' ? (
                    <SystemWeatherTab
                      weather={weather}
                      weatherLoading={weatherLoading}
                      weatherError={weatherError}
                      onRefreshWeather={() => void loadWeather()}
                      isActiveView={expanded && activePageId === 'system'}
                    />
                  ) : (
                    <NotificationsTab
                      notifications={notifHistory}
                      now={now}
                      loading={notifHistoryLoading}
                      enabled={settings.showNotifications}
                      onRefresh={() => void loadNotificationHistory()}
                      onOpenApp={(item) => {
                        toggleExpand(false)
                        void invoke('open_notification_app', {
                          appName: item.app,
                          appId: item.app_id ?? null,
                        }).catch(() => {})
                      }}
                      onDismiss={handleDismissHistoryItem}
                      onClearAll={handleClearHistory}
                    />
                  )}
                  </Suspense>
                  )}
                </PageSlide>
                )
              })}
            </motion.div>
          </div>

          {/* Settings Overlay */}
          <AnimatePresence>
            {settingsOpen && (
              <Suspense fallback={null}>
              <SettingsOverlay
                settings={settings}
                onUpdate={updateSetting}
                onReset={resetSettings}
                onClose={() => setSettingsOpen(false)}
                calendarCount={calendarState.events.length}
                calendarLoading={calendarState.loading}
                calendarError={calendarState.error}
                onSyncCalendars={() => void calendarState.sync()}
                agyModels={agyModels}
                agyModelsLoading={agyModelsLoading}
                onRefreshModels={() => void loadAgyModels()}
                onTestNotification={() => {
                  toggleExpand(false)
                  window.setTimeout(() => {
                    void invoke('trigger_test_notification').catch(() => {})
                  }, 380)
                }}
                onTestIncomingCall={() => {
                  toggleExpand(false)
                  window.setTimeout(() => {
                    void invoke('trigger_test_incoming_call').catch(() => {})
                  }, 380)
                }}
                discordRpcConnected={discordVoice.connected}
                discordRpcUser={discordRpcUser}
                discordRpcConnecting={discordRpcConnecting}
                discordRpcError={discordRpcError}
                discordSecretInput={discordSecretInput}
                onDiscordSecretInputChange={setDiscordSecretInput}
                discordHasSavedSecret={discordSecretStatus.has_client_secret}
                onClearDiscordSecret={() => void handleClearDiscordSecret()}
                onConnectDiscordRpc={() => void handleConnectDiscordRpc()}
                onDisconnectDiscordRpc={() => void handleDisconnectDiscordRpc()}
              />
              </Suspense>
            )}
          </AnimatePresence>

          {expanded && fileDragOver && (
            <div className="pointer-events-none absolute inset-2 z-30 flex flex-col items-center justify-center gap-2 rounded-[26px] border-2 border-dashed border-[#34D399]/70 bg-[#0B0C10]/78 backdrop-blur-md">
              <div className="flex h-11 w-11 items-center justify-center rounded-2xl border border-[#34D399]/40 bg-[#34D399]/18 text-[#34D399]">
                <Upload className="h-5 w-5 animate-bounce" />
              </div>
              <div className="font-display text-sm font-semibold text-white">
                Suelta para guardar en Archivos
              </div>
              <div className="text-[11px] text-[#A1A6B3]">
                Carpetas o archivos listos para abrir con un clic
              </div>
            </div>
          )}
        </motion.div>
      </motion.div>
    </div>
  )
}

export default App
