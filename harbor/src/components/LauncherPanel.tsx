import { invoke } from '@tauri-apps/api/core'
import { motion } from 'framer-motion'
import {
  Activity,
  AppWindow,
  Calculator,
  Check,
  ExternalLink,
  FolderOpen,
  Globe,
  Image as ImageIcon,
  Lock,
  MessageSquare,
  Moon,
  Phone,
  Pin,
  PinOff,
  Plus,
  Power,
  RefreshCw,
  RotateCw,
  Search,
  Send,
  Settings,
  Shield,
  Smartphone,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react'
import { Suspense, lazy, useEffect, useMemo, useRef, useState } from 'react'

const AgyQuickChat = lazy(() =>
  import('./AgyQuickChat').then((m) => ({ default: m.AgyQuickChat })),
)
import type {
  JellyPreset,
  LauncherApp,
  PhoneLinkState,
  PinnedApp,
  WindowItem,
} from '../types'
import {
  evalMathExpression,
  fuzzyScore,
  getFrecencyScore,
  parseWebTarget,
  recordAppLaunch,
  type WebTarget,
} from '../utils/launcherEngine'
import { readPersistentItem, writePersistentItem } from '../utils/persistentStore'

interface PhoneAppItem {
  package_id: string
  name: string
  device_id: string
  launch_uri: string
  icon_data_url: string | null
}

const PHONE_PINNED_STORAGE_KEY = 'harbor.phonePinnedPackages.v2'
let cachedPhoneApps: PhoneAppItem[] | null = null

function loadPinnedPhonePackages(): string[] | null {
  const saved = readPersistentItem<unknown>(PHONE_PINNED_STORAGE_KEY)
  if (!Array.isArray(saved)) return null
  return saved.filter((id): id is string => typeof id === 'string' && id.trim().length > 0)
}

interface Props {
  openWindows: WindowItem[]
  pinnedIds: Set<string>
  onLaunchApp: (path: string, options?: { asAdmin?: boolean; key?: string }) => void
  onFocusWindow: (hwnd: number) => void
  onPinApp: (app: PinnedApp) => void
  onUnpinApp: (id: string) => void
  onClose: () => void
  onCaptureGuard?: (capturing: boolean) => void
}

export function PhoneLinkCard({
  phoneLink,
  jellyPreset,
  onClose,
}: {
  phoneLink: PhoneLinkState
  jellyPreset: JellyPreset
  onClose: () => void
}) {
  const [phoneApps, setPhoneApps] = useState<PhoneAppItem[]>(() => cachedPhoneApps ?? [])
  const [pinnedPkgs, setPinnedPkgs] = useState<string[] | null>(loadPinnedPhonePackages)
  const [editingApps, setEditingApps] = useState(false)
  const [pickerQuery, setPickerQuery] = useState('')

  useEffect(() => {
    let active = true
    void invoke<PhoneAppItem[]>('get_phone_link_apps')
      .then((list) => {
        if (!active || !Array.isArray(list)) return
        cachedPhoneApps = list
        setPhoneApps(list)
        setPinnedPkgs((prev) => {
          if (prev !== null) return prev
          // First-time default: pick up to 8 real apps that have cached icons (or first 8)
          const withIcons = list.filter((a) => Boolean(a.icon_data_url))
          const defaults = (withIcons.length > 0 ? withIcons : list)
            .slice(0, 8)
            .map((a) => a.package_id)
          writePersistentItem(PHONE_PINNED_STORAGE_KEY, defaults)
          return defaults
        })
      })
      .catch(() => { })
    return () => {
      active = false
      cachedPhoneApps = null
    }
  }, [])

  const savePinnedPkgs = (next: string[]) => {
    setPinnedPkgs(next)
    writePersistentItem(PHONE_PINNED_STORAGE_KEY, next)
  }

  const openPhoneUri = (uri: string | null | undefined) => {
    if (!uri) return
    void invoke('open_phone_link_uri', { uri }).catch(() => { })
    onClose()
  }

  const togglePinPkg = (packageId: string) => {
    const current = pinnedPkgs ?? []
    if (current.includes(packageId)) {
      savePinnedPkgs(current.filter((p) => p !== packageId))
    } else {
      savePinnedPkgs([...current, packageId])
    }
  }

  const phoneAppsByPkg = useMemo(() => {
    const map = new Map<string, PhoneAppItem>()
    for (const app of phoneApps) {
      map.set(app.package_id, app)
    }
    return map
  }, [phoneApps])

  const pinnedMobileApps = useMemo(() => {
    const list = pinnedPkgs ?? []
    return list
      .map((pkg) => phoneAppsByPkg.get(pkg))
      .filter((item): item is PhoneAppItem => Boolean(item))
  }, [pinnedPkgs, phoneAppsByPkg])

  const pickerFiltered = useMemo(() => {
    const q = pickerQuery.trim().toLowerCase()
    const base = q
      ? phoneApps.filter(
          (a) =>
            a.name.toLowerCase().includes(q) || a.package_id.toLowerCase().includes(q),
        )
      : phoneApps
    return base.slice(0, 40)
  }, [phoneApps, pickerQuery])

  const pct = phoneLink.battery_percent
  const isCharging = phoneLink.charging
  const isLow = pct !== null && pct <= 20 && !isCharging
  const isFull = pct !== null && pct >= 90
  const batteryFill =
    pct === null
      ? 'rgba(255,255,255,0.4)'
      : isCharging || isFull
        ? '#6CCB5F'
        : pct <= 15
          ? '#F87171'
          : pct <= 30
            ? '#FBBF24'
            : 'rgba(255,255,255,0.88)'

  const spring =
    jellyPreset === 'suave'
      ? { type: 'spring' as const, stiffness: 340, damping: 28, mass: 0.9 }
      : jellyPreset === 'extremo'
        ? { type: 'spring' as const, stiffness: 300, damping: 11, mass: 0.95 }
        : { type: 'spring' as const, stiffness: 310, damping: 16, mass: 0.9 }

  return (
    <motion.div
      initial={{ opacity: 0, x: -24, scaleX: 0.78, scaleY: 0.72, filter: 'blur(6px)' }}
      animate={{ opacity: 1, x: 0, scaleX: 1, scaleY: 1, filter: 'blur(0px)' }}
      exit={{
        opacity: 0,
        x: -20,
        scaleX: 0.82,
        scaleY: 0.78,
        filter: 'blur(5px)',
        transition: { duration: 0.14, ease: 'easeIn' },
      }}
      transition={{
        ...spring,
        opacity: { duration: 0.16, delay: 0.04 },
        filter: { duration: 0.18, delay: 0.04 },
      }}
      style={{ transformOrigin: 'bottom left' }}
      onClick={(e) => e.stopPropagation()}
      className="optical-glass-island relative flex h-[376px] w-[256px] shrink-0 flex-col gap-2.5 overflow-hidden rounded-[22px] p-3.5 text-white"
    >
      <div className="glass-grain" />

      {/* Compact Fluent 2 Phone Card */}
      <div className="optical-surface relative z-10 rounded-xl p-2.5">
        <div className="flex items-center justify-between gap-2">
          <div className="flex min-w-0 items-center gap-2.5">
            <motion.button
              type="button"
              whileHover={{ scale: 1.05 }}
              whileTap={{ scale: 0.95 }}
              onClick={() => openPhoneUri(phoneLink.screen_url ?? phoneLink.app_url)}
              title="Abrir la pantalla del teléfono"
              className="group relative flex h-10 w-7 shrink-0 cursor-pointer items-center justify-center"
            >
              {phoneLink.wallpaper_image || phoneLink.frame_image ? (
                <>
                  {phoneLink.wallpaper_image && (
                    <img
                      src={phoneLink.wallpaper_image}
                      alt=""
                      className="absolute h-9 w-[22px] rounded-[3px] object-cover opacity-95 transition group-hover:brightness-110"
                    />
                  )}
                  {phoneLink.frame_image && (
                    <img
                      src={phoneLink.frame_image}
                      alt={phoneLink.device_name}
                      className="relative z-10 h-10 w-6 object-contain drop-shadow-[0_4px_10px_rgba(0,0,0,0.6)]"
                    />
                  )}
                </>
              ) : (
                <div className="flex h-9 w-6 items-center justify-center rounded-md border border-white/15 bg-white/[0.06]">
                  <Smartphone className="h-3.5 w-3.5 text-white/80" />
                </div>
              )}
            </motion.button>

            <div className="min-w-0">
              <div className="font-display truncate text-[12.5px] font-semibold tracking-tight text-white">
                {phoneLink.device_name}
              </div>
              <div className="mt-0.5 flex items-center gap-1.5 text-[10.5px] text-[#a1a8b5]">
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    phoneLink.connected ? 'bg-[#6CCB5F]' : 'bg-white/30'
                  }`}
                />
                {pct !== null ? (
                  <span
                    className={`font-mono-chip tabular-nums ${isLow ? 'animate-pulse' : ''}`}
                    style={{
                      color:
                        isCharging || isFull || pct <= 30 ? batteryFill : '#a1a8b5',
                    }}
                  >
                    {pct}%{isCharging ? ' ⚡' : ''}
                  </span>
                ) : (
                  <span>{phoneLink.connected ? 'Conectado' : 'Sin conexión'}</span>
                )}
              </div>
            </div>
          </div>

          <button
            type="button"
            onClick={() => openPhoneUri(phoneLink.app_url ?? 'ms-phone:')}
            title="Abrir Enlace Móvil"
            className="shrink-0 cursor-pointer rounded-lg border border-white/[0.1] bg-white/[0.05] px-2 py-1 text-[10.5px] font-medium text-white/80 transition hover:bg-white/[0.12] hover:text-white"
          >
            Ver
          </button>
        </div>

        <motion.button
          type="button"
          whileHover={{ scale: 1.015 }}
          whileTap={{ scale: 0.97 }}
          onClick={() => openPhoneUri(phoneLink.screen_url ?? phoneLink.app_url)}
          className="fluent-accent-btn mt-2.5 flex w-full cursor-pointer items-center justify-center gap-1.5 rounded-lg py-1.5 text-[11.5px]"
        >
          <Smartphone className="h-3.5 w-3.5" />
          <span>Abrir pantalla</span>
        </motion.button>
      </div>

      {/* Real Pinned Mobile Apps from Windows Phone Link */}
      <div className="optical-surface relative z-10 flex min-h-0 flex-1 flex-col rounded-xl p-2.5">
        <div className="mb-2 flex items-center justify-between gap-2">
          <span className="text-[11px] font-semibold text-[#a1a8b5]">
            Apps del móvil
          </span>
          <button
            type="button"
            onClick={() => {
              setEditingApps((v) => !v)
              setPickerQuery('')
            }}
            className={`cursor-pointer rounded-md border px-1.5 py-0.5 text-[10px] font-medium transition ${
              editingApps
                ? 'border-white/20 bg-white/[0.12] text-white'
                : 'border-white/[0.08] bg-white/[0.04] text-[#a1a8b5] hover:bg-white/[0.1] hover:text-white'
            }`}
          >
            {editingApps ? 'Listo' : '+ Anclar'}
          </button>
        </div>

        {editingApps ? (
          <div className="flex min-h-0 flex-1 flex-col gap-1.5">
            <input
              type="text"
              value={pickerQuery}
              onChange={(e) => setPickerQuery(e.target.value)}
              onKeyDown={(e) => e.stopPropagation()}
              placeholder={`Buscar entre ${phoneApps.length} apps del móvil...`}
              className="w-full rounded-md border border-white/[0.1] bg-black/25 px-2 py-1 text-[10.5px] text-white placeholder-[#6d7482] outline-none focus:border-[color:var(--win-accent-light)]/60"
            />
            <div className="nusa-scroll min-h-0 flex-1 space-y-1 overflow-y-auto pr-0.5">
              {pickerFiltered.map((app) => {
                const isPinned = (pinnedPkgs ?? []).includes(app.package_id)
                return (
                  <button
                    key={app.package_id}
                    type="button"
                    onClick={() => togglePinPkg(app.package_id)}
                    className={`flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg border px-2 py-1 text-left transition ${
                      isPinned
                        ? 'border-[color:var(--win-accent-light)]/45 bg-white/[0.09] text-white'
                        : 'border-transparent bg-white/[0.03] text-white/80 hover:bg-white/[0.07]'
                    }`}
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      {app.icon_data_url ? (
                        <img
                          src={app.icon_data_url}
                          alt={app.name}
                          className="h-5 w-5 shrink-0 rounded-md object-cover"
                        />
                      ) : (
                        <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded-md bg-white/10 text-[9px] font-semibold text-white/70">
                          {app.name.slice(0, 2).toUpperCase()}
                        </span>
                      )}
                      <span className="truncate text-[11px] font-medium">{app.name}</span>
                    </div>
                    {isPinned ? (
                      <Check
                        className="h-3.5 w-3.5 shrink-0"
                        style={{ color: 'var(--win-accent-light)' }}
                      />
                    ) : (
                      <Plus className="h-3 w-3 shrink-0 text-white/40" />
                    )}
                  </button>
                )
              })}
            </div>
          </div>
        ) : (
          <div className="nusa-scroll min-h-0 flex-1 overflow-y-auto pr-0.5">
            {pinnedMobileApps.length === 0 ? (
              <div className="flex h-full items-center justify-center text-center text-[10.5px] text-[#6d7482]">
                Pulsa + Anclar para elegir apps de tu móvil
              </div>
            ) : (
              <div className="grid grid-cols-4 gap-1.5">
                {pinnedMobileApps.map((app) => (
                  <motion.button
                    key={app.package_id}
                    type="button"
                    whileTap={{ scale: 0.94 }}
                    onClick={() => openPhoneUri(app.launch_uri)}
                    title={`Abrir ${app.name} en Enlace Móvil`}
                    className="flex w-full cursor-pointer flex-col items-center gap-1 rounded-lg border border-transparent p-1 transition hover:border-white/[0.1] hover:bg-white/[0.07]"
                  >
                    {app.icon_data_url ? (
                      <img
                        src={app.icon_data_url}
                        alt={app.name}
                        draggable={false}
                        className="h-8 w-8 rounded-lg object-cover shadow-sm"
                      />
                    ) : (
                      <span className="flex h-8 w-8 items-center justify-center rounded-lg border border-white/12 bg-white/[0.07] text-[10px] font-semibold text-white/80">
                        {app.name.slice(0, 2).toUpperCase()}
                      </span>
                    )}
                    <span className="w-full truncate text-center text-[9.5px] font-medium text-white/85">
                      {app.name}
                    </span>
                  </motion.button>
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      {/* Quick Phone & System Shortcuts at Bottom */}
      <div className="relative z-10 grid grid-cols-4 gap-1">
        <button
          type="button"
          onClick={() => openPhoneUri(phoneLink.messages_url ?? phoneLink.app_url)}
          title="Mensajes"
          className="optical-surface flex cursor-pointer items-center justify-center rounded-lg py-1.5 text-[#a1a8b5] transition hover:bg-white/[0.09] hover:text-white"
        >
          <MessageSquare className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => openPhoneUri(phoneLink.calls_url ?? phoneLink.app_url)}
          title="Llamadas"
          className="optical-surface flex cursor-pointer items-center justify-center rounded-lg py-1.5 text-[#a1a8b5] transition hover:bg-white/[0.09] hover:text-white"
        >
          <Phone className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => openPhoneUri(phoneLink.photos_url ?? phoneLink.app_url)}
          title="Fotos"
          className="optical-surface flex cursor-pointer items-center justify-center rounded-lg py-1.5 text-[#a1a8b5] transition hover:bg-white/[0.09] hover:text-white"
        >
          <ImageIcon className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={() => openPhoneUri(phoneLink.file_transfer_url ?? phoneLink.app_url)}
          title="Enviar archivo"
          className="optical-surface flex cursor-pointer items-center justify-center rounded-lg py-1.5 text-[#a1a8b5] transition hover:bg-white/[0.09] hover:text-white"
        >
          <Send className="h-3.5 w-3.5" />
        </button>
      </div>
    </motion.div>
  )
}

interface QuickAction {
  id: string
  label: string
  hint: string
  action: string
  danger?: boolean
  icon: React.ReactNode
}

const SYSTEM_ACTIONS: QuickAction[] = [
  {
    id: 'sys-explorer',
    label: 'Explorador de archivos',
    hint: 'Sistema',
    action: 'explorer',
    icon: <FolderOpen className="h-4 w-4" />,
  },
  {
    id: 'sys-settings',
    label: 'Configuración de Windows',
    hint: 'Sistema',
    action: 'settings',
    icon: <Settings className="h-4 w-4" />,
  },
  {
    id: 'sys-taskmgr',
    label: 'Administrador de tareas',
    hint: 'Sistema',
    action: 'taskmgr',
    icon: <Activity className="h-4 w-4" />,
  },
  {
    id: 'sys-recycle',
    label: 'Papelera de reciclaje',
    hint: 'Sistema',
    action: 'recycle_bin',
    icon: <Trash2 className="h-4 w-4" />,
  },
  {
    id: 'sys-lock',
    label: 'Bloquear sesión',
    hint: 'Energía',
    action: 'lock',
    icon: <Lock className="h-4 w-4" />,
  },
  {
    id: 'sys-sleep',
    label: 'Suspender equipo',
    hint: 'Energía',
    action: 'sleep',
    icon: <Moon className="h-4 w-4" />,
  },
  {
    id: 'sys-restart',
    label: 'Reiniciar PC',
    hint: 'Energía',
    action: 'restart',
    danger: true,
    icon: <RotateCw className="h-4 w-4" />,
  },
  {
    id: 'sys-shutdown',
    label: 'Apagar PC',
    hint: 'Energía',
    action: 'shutdown',
    danger: true,
    icon: <Power className="h-4 w-4" />,
  },
]

type ResultRow =
  | { kind: 'calc'; key: string; expression: string; formatted: string; rawValue: string }
  | { kind: 'web'; key: string; target: WebTarget }
  | { kind: 'window'; key: string; win: WindowItem }
  | { kind: 'app'; key: string; app: LauncherApp; openWin?: WindowItem }
  | { kind: 'action'; key: string; action: QuickAction }

function exeStemFromPath(p: string): string {
  const file = p.replace(/\\/g, '/').split('/').pop() ?? ''
  return file.replace(/\.exe$/i, '').toLowerCase()
}

function findOpenWindowForApp(app: LauncherApp, windows: WindowItem[]): WindowItem | undefined {
  const appPathLower = app.path.toLowerCase()
  const appTargetLower = (app.target_exe ?? '').toLowerCase()
  const appTargetStem = appTargetLower ? exeStemFromPath(appTargetLower) : ''
  const appNameLower = app.name.toLowerCase()

  return windows.find((w) => {
    const wLaunch = (w.launch_path || '').toLowerCase()
    const wExe = (w.exe_path || '').toLowerCase()
    if (wLaunch && wLaunch === appPathLower) return true
    if (appTargetLower && wExe === appTargetLower) return true
    if (appTargetStem && appTargetStem !== 'update' && exeStemFromPath(wExe) === appTargetStem) {
      return true
    }
    if (w.app_name.toLowerCase() === appNameLower) return true
    return false
  })
}

function canElevateApp(app: LauncherApp): boolean {
  return !app.path.toLowerCase().endsWith('.url')
}

function canRevealApp(app: LauncherApp): boolean {
  if (app.target_exe) return true
  const low = app.path.toLowerCase()
  return !low.startsWith('shell:') && !low.endsWith('.url')
}

function resolveDesktopPath(app: LauncherApp): string {
  return app.target_exe || app.path
}

interface RowMenuState {
  x: number
  y: number
  row: Extract<ResultRow, { kind: 'app' | 'window' }>
}

// Persist loaded app list and icons across Launcher open/close cycles for instant frame-1 rendering
let cachedApps: LauncherApp[] | null = null
const cachedIcons: Record<string, string> = {}

export function LauncherPanel({
  openWindows,
  pinnedIds,
  onLaunchApp,
  onFocusWindow,
  onPinApp,
  onUnpinApp,
  onClose,
  onCaptureGuard,
}: Props) {
  const [query, setQuery] = useState('')
  const [apps, setApps] = useState<LauncherApp[]>(() => cachedApps ?? [])
  const [icons, setIcons] = useState<Record<string, string>>(() => ({ ...cachedIcons }))
  const [loading, setLoading] = useState(() => cachedApps === null)
  const [refreshing, setRefreshing] = useState(false)
  const [copiedCalc, setCopiedCalc] = useState(false)
  const [selectedIdx, setSelectedIdx] = useState(0)
  const [agyOpen, setAgyOpen] = useState(false)
  const [agyInitialPrompt, setAgyInitialPrompt] = useState<string | null>(null)
  const [rowMenu, setRowMenu] = useState<RowMenuState | null>(null)
  const panelRef = useRef<HTMLDivElement | null>(null)
  const inputRef = useRef<HTMLInputElement | null>(null)
  const listRef = useRef<HTMLDivElement | null>(null)
  const requestedRef = useRef<Set<string>>(new Set(Object.keys(cachedIcons)))

  const loadApps = (forceRefresh = false) => {
    if (forceRefresh) setRefreshing(true)
    void invoke<LauncherApp[]>('get_installed_apps', { forceRefresh })
      .then((list) => {
        cachedApps = list
        setApps(list)
        setLoading(false)
        setRefreshing(false)
      })
      .catch(() => {
        setLoading(false)
        setRefreshing(false)
      })
  }

  useEffect(() => {
    loadApps(false)
  }, [])

  // Guarantee the search input is immediately focused when Launcher opens (via Win key, hotkey, or dock click)
  useEffect(() => {
    if (agyOpen) return
    const focusInput = () => {
      const el = inputRef.current
      if (el && document.activeElement !== el) {
        el.focus({ preventScroll: true })
      }
    }

    focusInput()
    const rafId = window.requestAnimationFrame(focusInput)
    const t1 = window.setTimeout(focusInput, 35)
    const t2 = window.setTimeout(focusInput, 110)

    const onWindowFocus = () => {
      focusInput()
    }
    const onGlobalKeyDown = (e: KeyboardEvent) => {
      const el = inputRef.current
      if (!el || document.activeElement === el) return
      if (e.ctrlKey || e.metaKey || e.altKey) return
      if (e.key.length === 1) {
        el.focus({ preventScroll: true })
        setQuery((prev) => prev + e.key)
        e.preventDefault()
      } else if (e.key === 'Backspace') {
        el.focus({ preventScroll: true })
        setQuery((prev) => prev.slice(0, -1))
        e.preventDefault()
      }
    }

    window.addEventListener('focus', onWindowFocus)
    window.addEventListener('keydown', onGlobalKeyDown)
    return () => {
      window.cancelAnimationFrame(rafId)
      window.clearTimeout(t1)
      window.clearTimeout(t2)
      window.removeEventListener('focus', onWindowFocus)
      window.removeEventListener('keydown', onGlobalKeyDown)
    }
  }, [agyOpen])

  const rows = useMemo<ResultRow[]>(() => {
    const rawQ = query.trim()
    const out: ResultRow[] = []
    const nowMs = Date.now()

    if (rawQ.length > 0) {
      // 1. Inline Math Calculator
      const calc = evalMathExpression(rawQ)
      if (calc) {
        out.push({
          kind: 'calc',
          key: `calc-${calc.rawValue}`,
          expression: calc.expression,
          formatted: calc.formatted,
          rawValue: calc.rawValue,
        })
      }

      // 2. Direct URL or explicit search (`?query` / `g query`)
      const web = parseWebTarget(rawQ)
      if (web) {
        out.push({ kind: 'web', key: `web-${web.url}`, target: web })
      }

      // 3. Fuzzy + Frecency ranked apps (deduplicated with open windows!)
      const matchedHwnds = new Set<number>()
      const scoredApps: { app: LauncherApp; openWin?: WindowItem; score: number }[] = []

      for (const app of apps) {
        const score = fuzzyScore(app.name, rawQ)
        if (score === null) continue
        const openWin = findOpenWindowForApp(app, openWindows)
        if (openWin) matchedHwnds.add(openWin.hwnd)
        const frec = getFrecencyScore(app.path, nowMs)
        const openBoost = openWin ? 14 : 0
        scoredApps.push({ app, openWin, score: score + frec * 0.55 + openBoost })
      }

      scoredApps.sort((a, b) => b.score - a.score || a.app.name.localeCompare(b.app.name))

      // 4. Open windows whose specific window title matched (not already represented by an app row)
      const scoredWindows: { win: WindowItem; score: number }[] = []
      for (const win of openWindows) {
        if (matchedHwnds.has(win.hwnd)) continue
        const sTitle = fuzzyScore(win.title, rawQ)
        const sApp = fuzzyScore(win.app_name, rawQ)
        const best = Math.max(sTitle ?? -1, sApp ?? -1)
        if (best >= 0) {
          scoredWindows.push({ win, score: best + (win.is_focused ? 4 : 0) })
        }
      }
      scoredWindows.sort((a, b) => b.score - a.score)

      for (const { win } of scoredWindows.slice(0, 6)) {
        out.push({ kind: 'window', key: `win-${win.hwnd}`, win })
      }

      for (const { app, openWin } of scoredApps.slice(0, 24)) {
        out.push({ kind: 'app', key: `app-${app.path}`, app, openWin })
      }

      // 5. System actions (fuzzy matched)
      for (const act of SYSTEM_ACTIONS) {
        const sLabel = fuzzyScore(act.label, rawQ)
        const sHint = fuzzyScore(act.hint, rawQ)
        if (sLabel !== null || sHint !== null) {
          out.push({ kind: 'action', key: act.id, action: act })
        }
      }

      // 6. Fallback Antigravity AI prompt when no local apps/windows/actions matched
      if (out.length === 0 && rawQ.length >= 2) {
        out.push({
          kind: 'web',
          key: `agy-fallback-${rawQ}`,
          target: {
            kind: 'agy',
            prompt: rawQ,
            label: `Preguntar a Antigravity: «${rawQ}»`,
            sublabel: 'Abrir chat rápido con agy',
          },
        })
      }
    } else {
      // Empty query: open windows (up to 4) + apps ranked by Frecency (most used / recent first!)
      const shownHwnds = new Set<number>()
      for (const win of openWindows.slice(0, 4)) {
        shownHwnds.add(win.hwnd)
        out.push({ kind: 'window', key: `win-${win.hwnd}`, win })
      }

      const rankedApps = apps
        .map((app) => ({
          app,
          openWin: findOpenWindowForApp(app, openWindows),
          frec: getFrecencyScore(app.path, nowMs),
        }))
        .filter((item) => !(item.openWin && shownHwnds.has(item.openWin.hwnd)))
        .sort((a, b) => {
          if (b.frec !== a.frec) return b.frec - a.frec
          return a.app.name.localeCompare(b.app.name)
        })
        .slice(0, 28)

      for (const { app, openWin } of rankedApps) {
        out.push({ kind: 'app', key: `app-${app.path}`, app, openWin })
      }
    }

    return out
  }, [query, openWindows, apps])

  // Lazy load icons for all displayed launcher apps (and cache across opens)
  useEffect(() => {
    let active = true
    const visibleApps = rows.filter(
      (r): r is Extract<ResultRow, { kind: 'app' }> => r.kind === 'app',
    )

    for (const row of visibleApps) {
      const path = row.app.path
      if (requestedRef.current.has(path)) continue
      requestedRef.current.add(path)
      void invoke<string | null>('get_app_icon', { path })
        .then((url) => {
          if (url) {
            cachedIcons[path] = url
            if (active) {
              setIcons((prev) => ({ ...prev, [path]: url }))
            }
          }
        })
        .catch(() => { })
    }

    return () => {
      active = false
    }
  }, [rows])

  useEffect(() => {
    setSelectedIdx(0)
    setCopiedCalc(false)
    setRowMenu(null)
  }, [query])

  // Keep keyboard-selected row smoothly scrolled into view
  useEffect(() => {
    const container = listRef.current
    if (!container) return
    const activeEl = container.querySelector<HTMLElement>(`[data-row-idx="${selectedIdx}"]`)
    activeEl?.scrollIntoView({ block: 'nearest' })
  }, [selectedIdx])

  const executeRow = (
    row: ResultRow,
    opts?: { forceNew?: boolean; asAdmin?: boolean },
  ) => {
    if (row.kind === 'calc') {
      void navigator.clipboard?.writeText(row.rawValue).catch(() => { })
      setCopiedCalc(true)
      window.setTimeout(() => onClose(), 320)
      return
    }
    if (row.kind === 'web') {
      if (row.target.kind === 'agy') {
        setAgyInitialPrompt(row.target.prompt ?? null)
        setAgyOpen(true)
        setQuery('')
        return
      }
      if (row.target.url) {
        onLaunchApp(row.target.url)
        onClose()
      }
      return
    }
    if (row.kind === 'window') {
      if ((opts?.forceNew || opts?.asAdmin) && (row.win.exe_path || row.win.launch_path)) {
        const launchTarget = opts?.asAdmin
          ? row.win.exe_path || row.win.launch_path
          : row.win.launch_path || row.win.exe_path
        recordAppLaunch(launchTarget)
        onLaunchApp(launchTarget, { asAdmin: opts?.asAdmin })
      } else {
        onFocusWindow(row.win.hwnd)
      }
      onClose()
      return
    }
    if (row.kind === 'app') {
      recordAppLaunch(row.app.path)
      if (row.openWin && !opts?.forceNew && !opts?.asAdmin) {
        onFocusWindow(row.openWin.hwnd)
      } else {
        const launchTarget = opts?.asAdmin ? resolveDesktopPath(row.app) : row.app.path
        onLaunchApp(launchTarget, { asAdmin: opts?.asAdmin, key: row.app.path })
      }
      onClose()
      return
    }
    if (row.kind === 'action') {
      void invoke('run_system_action', { action: row.action.action }).catch(() => { })
      onClose()
    }
  }

  const togglePinForApp = (app: LauncherApp) => {
    const id = (app.target_exe || app.path).toLowerCase()
    if (pinnedIds.has(id)) {
      onUnpinApp(id)
    } else {
      onPinApp({
        id,
        name: app.name,
        launch_path: app.path,
        exe_path: app.target_exe ?? '',
        icon: icons[app.path] ?? app.icon ?? null,
      })
    }
  }

  const openRowContextMenu = (
    e: React.MouseEvent,
    row: Extract<ResultRow, { kind: 'app' | 'window' }>,
  ) => {
    e.preventDefault()
    e.stopPropagation()
    const rect = panelRef.current?.getBoundingClientRect()
    if (!rect) return
    const menuW = 206
    const menuH = 168
    const x = Math.max(10, Math.min(rect.width - menuW - 10, e.clientX - rect.left))
    const y = Math.max(10, Math.min(rect.height - menuH - 10, e.clientY - rect.top))
    setRowMenu({ x, y, row })
  }

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape' || e.key === 'F23' || e.code === 'F23' || e.keyCode === 134) {
      e.preventDefault()
      e.stopPropagation()
      if (rowMenu) {
        setRowMenu(null)
        return
      }
      onClose()
      return
    }
    if (e.key === 'Tab') {
      e.preventDefault()
      e.stopPropagation()
      const q = query.trim()
      setAgyInitialPrompt(q || null)
      setAgyOpen(true)
      setQuery('')
      return
    }
    if (e.key === 'ArrowDown') {
      e.preventDefault()
      setRowMenu(null)
      setSelectedIdx((i) => (rows.length > 0 ? (i + 1) % rows.length : 0))
      return
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault()
      setRowMenu(null)
      setSelectedIdx((i) => (rows.length > 0 ? (i - 1 + rows.length) % rows.length : 0))
      return
    }

    const current = rows[selectedIdx]
    if (!current) return

    if (e.key === 'Enter') {
      e.preventDefault()
      executeRow(current, {
        forceNew: e.shiftKey && !e.ctrlKey,
        asAdmin: e.ctrlKey && e.shiftKey,
      })
      return
    }

    // Ctrl+P: Pin / Unpin selected app
    if (e.ctrlKey && e.key.toLowerCase() === 'p' && current.kind === 'app') {
      e.preventDefault()
      togglePinForApp(current.app)
      return
    }

    // Ctrl+O: Open containing folder of selected app
    if (e.ctrlKey && e.key.toLowerCase() === 'o' && current.kind === 'app') {
      e.preventDefault()
      if (canRevealApp(current.app)) {
        void invoke('open_app_location', { path: resolveDesktopPath(current.app) }).catch(() => { })
        onClose()
      }
    }
  }

  const selectedRow = rows[selectedIdx]
  const shortcutHint = useMemo(() => {
    if (!selectedRow) return null
    if (selectedRow.kind === 'calc') return 'Enter Copiar resultado'
    if (selectedRow.kind === 'web') {
      return selectedRow.target.kind === 'agy'
        ? 'Enter Preguntar a Antigravity'
        : 'Enter Abrir en navegador'
    }
    if (selectedRow.kind === 'window') {
      return 'Enter Enfocar · Shift+Enter Nueva · Ctrl+Shift+Enter Admin'
    }
    if (selectedRow.kind === 'app') {
      const base = selectedRow.openWin ? 'Enter Enfocar · Shift+Enter Nueva' : 'Enter Abrir'
      const admin = canElevateApp(selectedRow.app) ? ' · Ctrl+Shift+Enter Admin' : ''
      const folder = canRevealApp(selectedRow.app) ? ' · Ctrl+O Carpeta' : ''
      return `${base}${admin}${folder}`
    }
    return 'Enter Ejecutar'
  }, [selectedRow])

  if (agyOpen) {
    return (
      <Suspense fallback={null}>
        <AgyQuickChat
          initialPrompt={agyInitialPrompt}
          onCaptureGuard={onCaptureGuard}
          onBack={() => {
            setAgyOpen(false)
            setAgyInitialPrompt(null)
            window.setTimeout(() => inputRef.current?.focus(), 30)
          }}
          onClose={onClose}
        />
      </Suspense>
    )
  }

  return (
    <div
      ref={panelRef}
      onKeyDown={handleKeyDown}
      onClick={(e) => {
        e.stopPropagation()
        if (rowMenu) setRowMenu(null)
      }}
      className="relative flex h-[376px] w-[480px] flex-col p-3.5 text-white"
    >
      {/* Search bar */}
      <div className="relative z-10 mb-2.5 flex items-center gap-2 rounded-xl border border-white/[0.1] bg-white/[0.05] px-3 py-2 focus-within:border-[color:var(--win-accent-light)]/50">
        <Search className="h-4 w-4 shrink-0 text-[#a1a8b5]" />
        <input
          ref={inputRef}
          autoFocus
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Buscar apps, archivos o preguntar a la IA..."
          className="min-w-0 flex-1 bg-transparent text-[13px] text-white placeholder-[#6d7482] focus:outline-none select-text"
        />
        {query ? (
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                const q = query.trim()
                setAgyInitialPrompt(q || null)
                setAgyOpen(true)
                setQuery('')
              }}
              title="Enviar directo a Antigravity (Tab)"
              style={{
                borderColor: 'rgba(var(--win-accent-light-rgb), 0.35)',
                backgroundColor: 'rgba(var(--win-accent-rgb), 0.18)',
                color: 'var(--win-accent-light)',
              }}
              className="flex cursor-pointer items-center gap-1 rounded-md border px-2 py-0.5 text-[10.5px] font-semibold transition hover:brightness-110"
            >
              <Sparkles className="h-3 w-3" />
              <span>IA</span>
            </button>
            <button
              type="button"
              onClick={() => setQuery('')}
              className="flex h-5 w-5 cursor-pointer items-center justify-center rounded-full text-white/45 hover:bg-white/12 hover:text-white"
            >
              <X className="h-3 w-3" />
            </button>
          </div>
        ) : (
          <div className="flex items-center gap-1">
            <button
              type="button"
              title="Abrir chat rápido con Antigravity (Tab)"
              onClick={() => {
                setAgyInitialPrompt(null)
                setAgyOpen(true)
              }}
              style={{
                borderColor: 'rgba(var(--win-accent-light-rgb), 0.3)',
                backgroundColor: 'rgba(var(--win-accent-rgb), 0.14)',
                color: 'var(--win-accent-light)',
              }}
              className="flex cursor-pointer items-center gap-1 rounded-md border px-2 py-0.5 text-[10.5px] font-semibold transition hover:brightness-110"
            >
              <Sparkles className="h-3 w-3" />
              <span>IA</span>
            </button>
            <button
              type="button"
              title="Reindexar aplicaciones instaladas"
              onClick={() => loadApps(true)}
              className="flex h-6 w-6 cursor-pointer items-center justify-center rounded-md text-[#a1a8b5] transition hover:bg-white/10 hover:text-white"
            >
              <RefreshCw className={`h-3 w-3 ${refreshing ? 'animate-spin' : ''}`} />
            </button>
          </div>
        )}
      </div>

      {/* Results list */}
      <div
        ref={listRef}
        className="nusa-scroll relative z-10 min-h-0 flex-1 space-y-1 overflow-y-auto pr-1"
      >
        {loading && rows.length === 0 ? (
          <div className="flex h-full items-center justify-center text-xs text-white/45">
            Indexando aplicaciones...
          </div>
        ) : rows.length === 0 ? (
          <div className="flex h-full items-center justify-center text-xs text-white/45">
            Sin resultados para "{query}"
          </div>
        ) : (
          rows.map((row, idx) => {
            const active = idx === selectedIdx

            if (row.kind === 'calc') {
              return (
                <div
                  key={row.key}
                  data-row-idx={idx}
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onClick={() => executeRow(row)}
                  className={`flex cursor-pointer items-center justify-between gap-3 rounded-xl border px-3 py-2.5 transition ${
                    active
                      ? 'border-white/20 bg-white/14'
                      : 'border-white/10 bg-white/[0.06] hover:bg-white/10'
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-[#34D399]/30 bg-[#34D399]/15 text-[#34D399]">
                      {copiedCalc ? (
                        <Check className="h-3.5 w-3.5" />
                      ) : (
                        <Calculator className="h-3.5 w-3.5" />
                      )}
                    </div>
                    <div className="min-w-0">
                      <div className="font-mono-chip truncate text-[10.5px] text-white/45">
                        {row.expression}
                      </div>
                      <div className="font-display text-base font-semibold tracking-tight text-white tabular-nums">
                        = {row.formatted}
                      </div>
                    </div>
                  </div>
                  <span className="font-mono-chip shrink-0 rounded-md border border-white/12 bg-white/[0.06] px-2 py-0.5 text-[9.5px] text-white/65">
                    {copiedCalc ? 'Copiado' : 'Copiar'}
                  </span>
                </div>
              )
            }

            if (row.kind === 'web') {
              const isAgy = row.target.kind === 'agy'
              return (
                <div
                  key={row.key}
                  data-row-idx={idx}
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onClick={() => executeRow(row)}
                  className={`flex cursor-pointer items-center gap-2.5 rounded-xl px-2.5 py-2 transition ${
                    active ? 'bg-white/14' : 'hover:bg-white/[0.07]'
                  }`}
                >
                  <div
                    className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border ${
                      isAgy
                        ? 'border-[#34D399]/30 bg-[#34D399]/14 text-[#34D399]'
                        : 'border-white/12 bg-white/[0.06] text-white/80'
                    }`}
                  >
                    {isAgy ? <Sparkles className="h-3.5 w-3.5" /> : <Globe className="h-3.5 w-3.5" />}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium text-white">
                      {row.target.label}
                    </div>
                    <div className="truncate text-[10.5px] text-white/45">
                      {row.target.sublabel}
                    </div>
                  </div>
                  {isAgy ? (
                    <span className="font-mono-chip shrink-0 rounded-md border border-[#34D399]/25 bg-[#34D399]/10 px-1.5 py-0.5 text-[9.5px] text-[#34D399]">
                      agy
                    </span>
                  ) : (
                    <ExternalLink className="h-3.5 w-3.5 shrink-0 text-white/40" />
                  )}
                </div>
              )
            }

            if (row.kind === 'window') {
              const canAdminWin = Boolean(row.win.exe_path || row.win.launch_path)
              return (
                <div
                  key={row.key}
                  data-row-idx={idx}
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onContextMenu={(e) => openRowContextMenu(e, row)}
                  onClick={(e) =>
                    executeRow(row, {
                      forceNew: e.shiftKey && !e.ctrlKey,
                      asAdmin: e.ctrlKey && e.shiftKey,
                    })
                  }
                  className={`group flex cursor-pointer items-center gap-2.5 rounded-xl px-2.5 py-2 transition ${
                    active ? 'bg-white/14' : 'hover:bg-white/[0.07]'
                  }`}
                >
                  <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-white/10 bg-white/[0.06]">
                    {row.win.icon ? (
                      <img src={row.win.icon} alt="" className="h-5 w-5 object-contain" />
                    ) : (
                      <AppWindow className="h-4 w-4 text-white/70" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium text-white">
                      {row.win.title}
                    </div>
                    <div className="truncate text-[10.5px] text-white/45">
                      {row.win.app_name}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-0.5">
                    {canAdminWin && (
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation()
                          executeRow(row, { asAdmin: true })
                        }}
                        title="Ejecutar como administrador (Ctrl+Shift+Enter)"
                        className={`flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-lg transition hover:bg-amber-400/15 hover:text-amber-300 ${
                          active
                            ? 'text-white/55 opacity-100'
                            : 'text-white/40 opacity-0 group-hover:opacity-100'
                        }`}
                      >
                        <Shield className="h-3 w-3" />
                      </button>
                    )}
                    <span
                      title="Ventana abierta"
                      className="mx-1 h-2 w-2 shrink-0 rounded-full bg-[#34D399] shadow-[0_0_8px_rgba(52,211,153,0.9)] ring-2 ring-[#34D399]/20"
                    />
                  </div>
                </div>
              )
            }

            if (row.kind === 'app') {
              const id = (row.app.target_exe || row.app.path).toLowerCase()
              const isPinned = pinnedIds.has(id)
              const iconUrl = icons[row.app.path] ?? row.app.icon ?? row.openWin?.icon
              const canAdmin = canElevateApp(row.app)
              const canReveal = canRevealApp(row.app)
              return (
                <div
                  key={row.key}
                  data-row-idx={idx}
                  onMouseEnter={() => setSelectedIdx(idx)}
                  onContextMenu={(e) => openRowContextMenu(e, row)}
                  onClick={(e) =>
                    executeRow(row, {
                      forceNew: e.shiftKey && !e.ctrlKey,
                      asAdmin: e.ctrlKey && e.shiftKey,
                    })
                  }
                  className={`group flex cursor-pointer items-center gap-2.5 rounded-xl px-2.5 py-2 transition ${
                    active ? 'bg-white/14' : 'hover:bg-white/[0.07]'
                  }`}
                >
                  <div className="flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border border-white/10 bg-white/[0.06]">
                    {iconUrl ? (
                      <img src={iconUrl} alt="" className="h-5 w-5 object-contain" />
                    ) : (
                      <span className="font-display text-xs font-semibold text-white/75">
                        {row.app.name.slice(0, 1).toUpperCase()}
                      </span>
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium text-white">
                      {row.app.name}
                    </div>
                    {row.openWin && (
                      <div className="truncate text-[10px] text-white/45">
                        {row.openWin.title}
                      </div>
                    )}
                  </div>

                  <div className="flex shrink-0 items-center gap-0.5">
                    {row.openWin && (
                      <span
                        title="Ventana abierta (Shift+Enter para nueva)"
                        className="mr-1.5 h-2 w-2 shrink-0 rounded-full bg-[#34D399] shadow-[0_0_8px_rgba(52,211,153,0.9)] ring-2 ring-[#34D399]/20"
                      />
                    )}
                    {canAdmin && (
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation()
                          executeRow(row, { asAdmin: true })
                        }}
                        title="Ejecutar como administrador (Ctrl+Shift+Enter)"
                        className={`flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-lg transition hover:bg-amber-400/15 hover:text-amber-300 ${
                          active
                            ? 'text-white/60 opacity-100'
                            : 'text-white/40 opacity-0 group-hover:opacity-100'
                        }`}
                      >
                        <Shield className="h-3 w-3" />
                      </button>
                    )}
                    {canReveal && (
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation()
                          void invoke('open_app_location', { path: resolveDesktopPath(row.app) }).catch(() => { })
                          onClose()
                        }}
                        title="Abrir ubicación del archivo (Ctrl+O)"
                        className="flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-lg text-white/40 opacity-0 transition hover:bg-white/14 hover:text-white group-hover:opacity-100"
                      >
                        <FolderOpen className="h-3 w-3" />
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation()
                        togglePinForApp(row.app)
                      }}
                      title={isPinned ? 'Desanclar del dock (Ctrl+P)' : 'Anclar al dock (Ctrl+P)'}
                      className={`flex h-6 w-6 shrink-0 cursor-pointer items-center justify-center rounded-lg transition ${
                        isPinned
                          ? 'bg-white/12 text-white'
                          : 'text-white/40 opacity-0 hover:bg-white/14 hover:text-white group-hover:opacity-100'
                      }`}
                    >
                      {isPinned ? <PinOff className="h-3 w-3" /> : <Pin className="h-3 w-3" />}
                    </button>
                  </div>
                </div>
              )
            }

            return (
              <div
                key={row.key}
                data-row-idx={idx}
                onMouseEnter={() => setSelectedIdx(idx)}
                onClick={() => executeRow(row)}
                className={`flex cursor-pointer items-center gap-2.5 rounded-xl px-2.5 py-2 transition ${
                  active ? 'bg-white/14' : 'hover:bg-white/[0.07]'
                }`}
              >
                <div
                  className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg border ${
                    row.action.danger
                      ? 'border-red-400/25 bg-red-500/15 text-red-300'
                      : 'border-white/10 bg-white/[0.06] text-white/80'
                  }`}
                >
                  {row.action.icon}
                </div>
                <div className="min-w-0 flex-1">
                  <div className="truncate text-xs font-medium text-white">
                    {row.action.label}
                  </div>
                </div>
                <span className="font-mono-chip shrink-0 text-[9.5px] uppercase tracking-wider text-white/40">
                  {row.action.hint}
                </span>
              </div>
            )
          })
        )}
      </div>

      {/* Quick Power & System Footer Strip + Dynamic Keyboard Hint */}
      <div className="relative z-10 mt-2 border-t border-white/10 pt-2">
        {shortcutHint && (
          <div className="mb-1.5 flex items-center justify-between px-0.5 font-mono-chip text-[9.5px] text-white/35">
            <span className="truncate">{shortcutHint}</span>
          </div>
        )}
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-1">
            {[
              { action: 'explorer', icon: <FolderOpen className="h-3.5 w-3.5" />, title: 'Explorador' },
              { action: 'settings', icon: <Settings className="h-3.5 w-3.5" />, title: 'Configuración' },
              { action: 'taskmgr', icon: <Activity className="h-3.5 w-3.5" />, title: 'Admin. de tareas' },
              { action: 'recycle_bin', icon: <Trash2 className="h-3.5 w-3.5" />, title: 'Papelera' },
            ].map((btn) => (
              <button
                key={btn.action}
                type="button"
                title={btn.title}
                onClick={() => {
                  void invoke('run_system_action', { action: btn.action }).catch(() => { })
                  onClose()
                }}
                className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-white/55 transition hover:bg-white/12 hover:text-white"
              >
                {btn.icon}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-1">
            <button
              type="button"
              title="Bloquear"
              onClick={() => {
                void invoke('run_system_action', { action: 'lock' }).catch(() => { })
                onClose()
              }}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-white/55 transition hover:bg-white/12 hover:text-white"
            >
              <Lock className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              title="Suspender"
              onClick={() => {
                void invoke('run_system_action', { action: 'sleep' }).catch(() => { })
                onClose()
              }}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-white/55 transition hover:bg-white/12 hover:text-white"
            >
              <Moon className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              title="Reiniciar"
              onClick={() => {
                void invoke('run_system_action', { action: 'restart' }).catch(() => { })
                onClose()
              }}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-white/55 transition hover:bg-amber-500/20 hover:text-amber-200"
            >
              <RotateCw className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              title="Apagar"
              onClick={() => {
                void invoke('run_system_action', { action: 'shutdown' }).catch(() => { })
                onClose()
              }}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg text-white/55 transition hover:bg-red-500/20 hover:text-red-300"
            >
              <Power className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      </div>

      {/* Inline Right-Click Context Menu inside Launcher Panel */}
      {rowMenu && (
        <div
          style={{ left: rowMenu.x, top: rowMenu.y }}
          onClick={(e) => e.stopPropagation()}
          className="absolute z-40"
        >
          <div className="optical-glass-island w-[206px] overflow-hidden rounded-2xl p-1.5 text-white shadow-2xl">
            <div className="glass-grain" />
            <div className="relative z-10 space-y-0.5">
              <div className="truncate px-2.5 py-1 font-display text-[11px] font-semibold text-white/55">
                {rowMenu.row.kind === 'app' ? rowMenu.row.app.name : rowMenu.row.win.app_name}
              </div>
              <button
                type="button"
                onClick={() => {
                  executeRow(rowMenu.row, { forceNew: true })
                  setRowMenu(null)
                }}
                className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-xs font-medium text-white/85 transition hover:bg-white/12 hover:text-white"
              >
                <Plus className="h-3.5 w-3.5" />
                <span>
                  {rowMenu.row.kind === 'window' || rowMenu.row.openWin ? 'Nueva ventana' : 'Abrir'}
                </span>
              </button>

              {(rowMenu.row.kind === 'window'
                ? Boolean(rowMenu.row.win.exe_path || rowMenu.row.win.launch_path)
                : canElevateApp(rowMenu.row.app)) && (
                <button
                  type="button"
                  onClick={() => {
                    executeRow(rowMenu.row, { asAdmin: true })
                    setRowMenu(null)
                  }}
                  className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-xs font-medium text-amber-200 transition hover:bg-amber-400/15 hover:text-amber-100"
                >
                  <Shield className="h-3.5 w-3.5 text-amber-300" />
                  <span>Ejecutar como admin.</span>
                </button>
              )}

              {(rowMenu.row.kind === 'window'
                ? Boolean(rowMenu.row.win.exe_path)
                : canRevealApp(rowMenu.row.app)) && (
                <button
                  type="button"
                  onClick={() => {
                    const target =
                      rowMenu.row.kind === 'window'
                        ? rowMenu.row.win.exe_path
                        : resolveDesktopPath(rowMenu.row.app)
                    void invoke('open_app_location', { path: target }).catch(() => { })
                    setRowMenu(null)
                    onClose()
                  }}
                  className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-xs font-medium text-white/85 transition hover:bg-white/12 hover:text-white"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  <span>Abrir ubicación</span>
                </button>
              )}

              {rowMenu.row.kind === 'app' &&
                (() => {
                  const menuApp = rowMenu.row.app
                  const isMenuPinned = pinnedIds.has(
                    (menuApp.target_exe || menuApp.path).toLowerCase(),
                  )
                  return (
                    <button
                      type="button"
                      onClick={() => {
                        togglePinForApp(menuApp)
                        setRowMenu(null)
                      }}
                      className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-xs font-medium text-white/85 transition hover:bg-white/12 hover:text-white"
                    >
                      {isMenuPinned ? (
                        <>
                          <PinOff className="h-3.5 w-3.5" />
                          <span>Desanclar del dock</span>
                        </>
                      ) : (
                        <>
                          <Pin className="h-3.5 w-3.5" />
                          <span>Anclar al dock</span>
                        </>
                      )}
                    </button>
                  )
                })()}
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
