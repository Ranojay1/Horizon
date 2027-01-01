import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import {
  AnimatePresence,
  LayoutGroup,
  motion,
  useMotionValue,
  useSpring,
  useTransform,
  useVelocity,
} from 'framer-motion'
import {
  AppWindow,
  Battery,
  BatteryCharging,
  FolderOpen,
  LayoutGrid,
  Moon,
  OctagonX,
  Pin,
  PinOff,
  Plus,
  Settings,
  Shield,
  Volume1,
  Volume2,
  VolumeX,
  X,
} from 'lucide-react'
import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { useDockSettings } from './hooks/useDockSettings'

const AudioPanel = lazy(() =>
  import('./components/AudioPanel').then((m) => ({ default: m.AudioPanel })),
)
const LauncherPanel = lazy(() =>
  import('./components/LauncherPanel').then((m) => ({ default: m.LauncherPanel })),
)
const PhoneLinkCard = lazy(() =>
  import('./components/LauncherPanel').then((m) => ({ default: m.PhoneLinkCard })),
)
const SettingsPanel = lazy(() =>
  import('./components/SettingsPanel').then((m) => ({ default: m.SettingsPanel })),
)
import { recordAppLaunch } from './utils/launcherEngine'
import type {
  AudioState,
  DockEntry,
  IconSizePreset,
  JellyPreset,
  PhoneLinkState,
  PinnedApp,
  PowerStatus,
  WindowItem,
} from './types'

type ActivePanel = 'launcher' | 'audio' | 'settings' | null

type HoveredState =
  | {
      kind: 'entry'
      id: string
      entryId: string
      offsetX: number
    }
  | {
      kind: 'utility'
      id: 'launcher' | 'volume' | 'dnd' | 'settings'
      label: string
      sublabel?: string
      offsetX: number
    }

interface ContextMenuState {
  entry: DockEntry
  offsetX: number
}

interface DockDragState {
  id: string
  kind: 'pinned' | 'running'
  fromIndex: number
  targetIndex: number | null
  offsetX: number
  entry: DockEntry
}

const REORDER_SPRING = {
  type: 'spring' as const,
  stiffness: 520,
  damping: 34,
  mass: 0.72,
}

function getJellySpring(preset: JellyPreset) {
  if (preset === 'suave') {
    return { type: 'spring' as const, stiffness: 360, damping: 28, mass: 0.9 }
  }
  if (preset === 'extremo') {
    return { type: 'spring' as const, stiffness: 320, damping: 11, mass: 0.92 }
  }
  return { type: 'spring' as const, stiffness: 330, damping: 16, mass: 0.9 }
}

function getPanelMorphSpring(preset: JellyPreset) {
  if (preset === 'suave') {
    return { type: 'spring' as const, stiffness: 330, damping: 28, mass: 0.9 }
  }
  if (preset === 'extremo') {
    return { type: 'spring' as const, stiffness: 295, damping: 14, mass: 0.92 }
  }
  return { type: 'spring' as const, stiffness: 315, damping: 21, mass: 0.88 }
}

function getHoverGlideSpring(preset: JellyPreset) {
  if (preset === 'suave') {
    return { type: 'spring' as const, stiffness: 360, damping: 27, mass: 0.82 }
  }
  if (preset === 'extremo') {
    return { type: 'spring' as const, stiffness: 310, damping: 13, mass: 0.88 }
  }
  return { type: 'spring' as const, stiffness: 340, damping: 18, mass: 0.84 }
}

function getHoverMorphSpring(preset: JellyPreset) {
  if (preset === 'suave') {
    return { type: 'spring' as const, stiffness: 350, damping: 26, mass: 0.84 }
  }
  if (preset === 'extremo') {
    return { type: 'spring' as const, stiffness: 295, damping: 12.5, mass: 0.9 }
  }
  return { type: 'spring' as const, stiffness: 325, damping: 17, mass: 0.86 }
}

const HALO_SPRING = {
  type: 'spring' as const,
  stiffness: 520,
  damping: 34,
  mass: 0.68,
}

function getIconDimensions(preset: IconSizePreset) {
  if (preset === 'compacto') {
    return { btn: 40, img: 24, radius: 13 }
  }
  if (preset === 'amplio') {
    return { btn: 50, img: 32, radius: 16 }
  }
  return { btn: 44, img: 28, radius: 14 }
}

function exeStem(path: string): string {
  const file = path.replace(/\\/g, '/').split('/').pop() ?? ''
  return file.replace(/\.exe$/i, '').toLowerCase()
}

export function App() {
  const {
    settings,
    updateSetting,
    resetSettings,
    pinned,
    pinApp,
    pinAppAt,
    unpinApp,
    movePinnedToIndex,
    reimportWindowsPinned,
    customIcons,
    setCustomIcon,
    removeCustomIcon,
  } = useDockSettings()

  const [windows, setWindows] = useState<WindowItem[]>([])
  const [dockVisible, setDockVisible] = useState(true)
  const [activePanel, setActivePanel] = useState<ActivePanel>(null)
  const [hovered, setHovered] = useState<HoveredState | null>(null)
  const [hoveredDockId, setHoveredDockId] = useState<string | null>(null)
  const [launchingIds, setLaunchingIds] = useState<Set<string>>(() => new Set())
  const [contextMenu, setContextMenu] = useState<ContextMenuState | null>(null)
  const [dockWidth, setDockWidth] = useState(420)
  const [audio, setAudio] = useState<AudioState>({
    volume: 50,
    muted: false,
    sessions: [],
    output_devices: [],
    input_devices: [],
  })
  const [power, setPower] = useState<PowerStatus>({
    has_battery: false,
    percent: 100,
    charging: false,
  })
  const [phoneLink, setPhoneLink] = useState<PhoneLinkState | null>(null)
  const [volToast, setVolToast] = useState<string | null>(null)
  const [dnd, setDnd] = useState<{ enabled: boolean; horizon: boolean; windows: boolean }>({
    enabled: false,
    horizon: false,
    windows: false,
  })
  const [dndToast, setDndToast] = useState<string | null>(null)
  const [dragState, setDragState] = useState<DockDragState | null>(null)
  const [snapResetX, setSnapResetX] = useState(false)

  const dockRef = useRef<HTMLDivElement | null>(null)
  const pinnedRowRef = useRef<HTMLDivElement | null>(null)
  const dockSizeRef = useRef<{ w: number; h: number }>({ w: 420, h: 66 })
  const hoverTimerRef = useRef<number | null>(null)
  const volToastTimerRef = useRef<number | null>(null)
  const dndToastTimerRef = useRef<number | null>(null)
  const launchTimersRef = useRef<Map<string, number>>(new Map())
  const panelOpenedAtRef = useRef<number>(0)
  const captureGuardRef = useRef<boolean>(false)
  const suppressClickUntilRef = useRef<number>(0)

  const triggerLaunchPulse = useCallback((entryId: string) => {
    const existing = launchTimersRef.current.get(entryId)
    if (existing) window.clearTimeout(existing)

    setLaunchingIds((prev) => {
      const next = new Set(prev)
      next.add(entryId)
      return next
    })

    const t = window.setTimeout(() => {
      launchTimersRef.current.delete(entryId)
      setLaunchingIds((prev) => {
        if (!prev.has(entryId)) return prev
        const next = new Set(prev)
        next.delete(entryId)
        return next
      })
    }, 2400)
    launchTimersRef.current.set(entryId, t)
  }, [])

  const jellySpring = useMemo(
    () => getJellySpring(settings.jellyPreset),
    [settings.jellyPreset],
  )
  const panelMorphSpring = useMemo(
    () => getPanelMorphSpring(settings.jellyPreset),
    [settings.jellyPreset],
  )
  const dims = useMemo(() => getIconDimensions(settings.iconSize), [settings.iconSize])

  // Initial load + live listener for Windows open windows
  useEffect(() => {
    let active = true
    void invoke<WindowItem[]>('get_open_windows')
      .then((list) => {
        if (active) setWindows(list)
      })
      .catch(() => {})

    const unlistenPromise = listen<WindowItem[]>('dock-windows', (ev) => {
      setWindows(ev.payload)
    })

    return () => {
      active = false
      void unlistenPromise.then((u) => u())
    }
  }, [])

  // Smart Auto-Hide visibility & Win-key Launcher toggle listeners from Rust
  useEffect(() => {
    const unlistenVis = listen<boolean>('dock-visibility', (ev) => {
      setDockVisible(ev.payload)
      if (!ev.payload) {
        setHovered(null)
        setHoveredDockId(null)
        setContextMenu(null)
      }
    })
    const unlistenLauncher = listen<boolean>('set-launcher-open', (ev) => {
      const open = ev.payload
      if (open) {
        panelOpenedAtRef.current = Date.now()
        setDockVisible(true)
        setContextMenu(null)
        setHovered(null)
        setActivePanel('launcher')
      } else {
        setActivePanel(null)
        setContextMenu(null)
        setHovered(null)
      }
    })
    const unlistenClearHover = listen('dock-clear-hover', () => {
      clearHoverTimer()
      setHovered(null)
      setHoveredDockId(null)
    })
    return () => {
      void unlistenVis.then((u) => u())
      void unlistenLauncher.then((u) => u())
      void unlistenClearHover.then((u) => u())
    }
  }, [])

  // Refresh audio & battery status
  const activePanelRef = useRef<ActivePanel>(activePanel)
  activePanelRef.current = activePanel

  const refreshAudio = useCallback(async () => {
    try {
      const st = await invoke<AudioState>('get_audio_state')
      setAudio((prev) =>
        activePanelRef.current !== 'audio' &&
        prev.volume === st.volume &&
        prev.muted === st.muted &&
        prev.sessions.length === st.sessions.length
          ? prev
          : st,
      )
    } catch {
      // Ignore
    }
  }, [])

  useEffect(() => {
    const startTimer = window.setTimeout(() => void refreshAudio(), activePanel === 'audio' ? 0 : 800)
    const id = setInterval(() => void refreshAudio(), activePanel === 'audio' ? 1500 : 15000)
    return () => {
      window.clearTimeout(startTimer)
      clearInterval(id)
    }
  }, [refreshAudio, activePanel])

  useEffect(() => {
    let active = true
    const pollPower = async () => {
      try {
        const st = await invoke<PowerStatus>('get_power_status')
        if (active) {
          setPower((prev) =>
            prev.has_battery === st.has_battery &&
            prev.percent === st.percent &&
            prev.charging === st.charging
              ? prev
              : st,
          )
        }
      } catch {
        // Ignore
      }
    }
    const startTimer = window.setTimeout(() => void pollPower(), 1200)
    const id = setInterval(() => void pollPower(), 30000)
    return () => {
      active = false
      window.clearTimeout(startTimer)
      clearInterval(id)
    }
  }, [])

  // Sync Horizon + native Windows 11 "No molestar" state with Zenith
  useEffect(() => {
    let active = true
    const syncDnd = async () => {
      try {
        const status = await invoke<{ enabled: boolean; horizon: boolean; windows: boolean }>(
          'get_do_not_disturb',
        )
        if (active) {
          setDnd((prev) =>
            prev.enabled === status.enabled &&
            prev.horizon === status.horizon &&
            prev.windows === status.windows
              ? prev
              : status,
          )
        }
      } catch {
        // Ignore
      }
    }
    void syncDnd()
    const id = window.setInterval(() => void syncDnd(), 3000)
    return () => {
      active = false
      window.clearInterval(id)
    }
  }, [])

  const showDndToastMsg = useCallback((msg: string) => {
    if (dndToastTimerRef.current) window.clearTimeout(dndToastTimerRef.current)
    setDndToast(msg)
    dndToastTimerRef.current = window.setTimeout(() => setDndToast(null), 1500)
  }, [])

  const toggleDoNotDisturb = useCallback(() => {
    const next = !dnd.horizon
    setDnd((prev) => ({ ...prev, enabled: next, horizon: next }))
    showDndToastMsg(next ? 'No molestar (App)' : 'Notificaciones ON')
    void invoke<{ enabled: boolean; horizon: boolean; windows: boolean }>('set_do_not_disturb', {
      enabled: next,
    })
      .then((res) => setDnd(res))
      .catch(() => {})
  }, [dnd.horizon, showDndToastMsg])

  // Refresh Phone Link companion state only on initial load (deferred) & while Launcher is open
  // (avoids reading & transferring base64 wallpaper/frame PNGs during initial dock boot)
  useEffect(() => {
    if (!settings.showPhoneLink) return
    let active = true
    const pollPhone = async () => {
      try {
        const st = await invoke<PhoneLinkState>('get_phone_link_state')
        if (active) setPhoneLink(st)
      } catch {
        // Ignore
      }
    }
    if (activePanel === 'launcher') {
      void pollPhone()
      const id = setInterval(() => void pollPhone(), 6000)
      return () => {
        active = false
        clearInterval(id)
      }
    }
    let startTimer: number | null = null
    if (phoneLink === null) {
      startTimer = window.setTimeout(() => void pollPhone(), 2500)
    }
    return () => {
      active = false
      if (startTimer !== null) window.clearTimeout(startTimer)
    }
  }, [settings.showPhoneLink, activePanel, phoneLink])

  // Merge pinned apps + open windows into unified Dock entries
  const { pinnedEntries, runningEntries, pinnedIds } = useMemo(() => {
    const pIds = new Set<string>(pinned.map((p) => p.id.toLowerCase()))
    const usedWindowHwnds = new Set<number>()

    const pEntries: DockEntry[] = pinned.map((p) => {
      const pIdLower = p.id.toLowerCase()
      const pStem = exeStem(p.exe_path || p.launch_path)
      const pNameLower = p.name.toLowerCase()

      const matched = windows.filter((w) => {
        if (usedWindowHwnds.has(w.hwnd)) return false
        if (w.app_id === pIdLower) return true
        if (pStem && pStem !== 'update' && exeStem(w.exe_path) === pStem) return true
        if (w.app_name.toLowerCase() === pNameLower) return true
        return false
      })

      for (const m of matched) usedWindowHwnds.add(m.hwnd)

      return {
        id: p.id,
        name: p.name,
        launchPath: p.launch_path,
        exePath: p.exe_path || matched[0]?.exe_path || '',
        icon: customIcons[pIdLower] || p.icon || matched[0]?.icon || null,
        pinned: true,
        windows: matched,
        isFocused: matched.some((w) => w.is_focused),
      }
    })

    // Group remaining unpinned running windows by app_id
    const runningMap = new Map<string, DockEntry>()
    for (const w of windows) {
      if (usedWindowHwnds.has(w.hwnd)) continue
      const wIdLower = w.app_id.toLowerCase()
      const customIcon = customIcons[wIdLower]
      const existing = runningMap.get(w.app_id)
      if (existing) {
        existing.windows.push(w)
        if (w.is_focused) existing.isFocused = true
        if (!existing.icon && (customIcon || w.icon)) existing.icon = customIcon || w.icon
      } else {
        runningMap.set(w.app_id, {
          id: w.app_id,
          name: w.app_name,
          launchPath: w.launch_path || w.exe_path,
          exePath: w.exe_path,
          icon: customIcon || w.icon,
          pinned: false,
          windows: [w],
          isFocused: w.is_focused,
        })
      }
    }

    return {
      pinnedEntries: pEntries,
      runningEntries: Array.from(runningMap.values()),
      pinnedIds: pIds,
    }
  }, [pinned, windows, customIcons])

  const allEntries = useMemo(
    () => [...pinnedEntries, ...runningEntries],
    [pinnedEntries, runningEntries],
  )

  const hoveredEntry = useMemo(
    () =>
      hovered && hovered.kind === 'entry'
        ? allEntries.find((e) => e.id === hovered.entryId) ?? null
        : null,
    [hovered, allEntries],
  )

  const closeActivePanel = useCallback(() => {
    setActivePanel(null)
    void invoke('restore_prev_focus').catch(() => {})
  }, [])

  const audioPanelOffsetX = Math.max(0, Math.round(dockWidth / 2 - 150))
  const activePanelOffsetX = activePanel === 'audio' ? audioPanelOffsetX : 0

  // Synchronize live dock & panel dimensions with Rust click-through hit-testing
  const syncHitBounds = useCallback(
    (focusWin = false) => {
      const { w: dockW, h: dockH } = dockSizeRef.current
      let panelOpen = false
      let panelIsHover = false
      let panelW = 0
      let panelH = 0
      let panelOffsetX = 0

      if (activePanel === 'launcher') {
        panelOpen = true
        const hasPhone = settings.showPhoneLink && Boolean(phoneLink?.available)
        panelW = hasPhone ? 760 : 490
        panelH = 394
        panelOffsetX = 0
      } else if (activePanel === 'settings') {
        panelOpen = true
        panelW = 450
        panelH = 385
        panelOffsetX = 0
      } else if (activePanel === 'audio') {
        panelOpen = true
        panelW = 352
        panelH = 425
        panelOffsetX = Math.max(0, dockW / 2 - 150)
      } else if (contextMenu) {
        panelOpen = true
        panelW = 224
        panelH = 310
        panelOffsetX = contextMenu.offsetX
      } else if (
        hovered &&
        hovered.kind === 'entry' &&
        hoveredEntry &&
        hoveredEntry.windows.length > 0 &&
        settings.showHoverLabels
      ) {
        panelOpen = true
        panelIsHover = true
        panelW = 266
        panelH = Math.min(250, 44 + hoveredEntry.windows.length * 36)
        panelOffsetX = hovered.offsetX
      }

      void invoke('update_hit_bounds', {
        dockW,
        dockH,
        panelOpen,
        panelIsHover,
        panelW,
        panelH,
        panelOffsetX,
        focusWindow: focusWin,
      }).catch(() => {})
    },
    [
      activePanel,
      contextMenu,
      hovered,
      hoveredEntry,
      settings.showHoverLabels,
      settings.showPhoneLink,
      phoneLink?.available,
    ],
  )

  // Track floating island pill size automatically
  useEffect(() => {
    const el = dockRef.current
    if (!el) return
    const ro = new ResizeObserver((entries) => {
      for (const entry of entries) {
        const rect = entry.target.getBoundingClientRect()
        const nextW = Math.ceil(rect.width)
        const nextH = Math.ceil(rect.height)
        dockSizeRef.current = { w: nextW, h: nextH }
        setDockWidth((prev) => (Math.abs(prev - nextW) > 1 ? nextW : prev))
        syncHitBounds(false)
      }
    })
    ro.observe(el)
    return () => ro.disconnect()
  }, [syncHitBounds])

  useEffect(() => {
    void invoke('set_launcher_open', { open: activePanel === 'launcher' }).catch(() => {})
  }, [activePanel])

  useEffect(() => {
    syncHitBounds(activePanel !== null || contextMenu !== null)
  }, [activePanel, contextMenu, hovered, hoveredEntry, syncHitBounds])

  // Close panels on outside click / OS window blur
  useEffect(() => {
    if (!activePanel && !contextMenu) return
    if (!settings.closeOnOutsideClick) return

    const handleBlur = () => {
      if (captureGuardRef.current) return
      if (Date.now() - panelOpenedAtRef.current < 450) return
      setActivePanel(null)
      setContextMenu(null)
    }

    const unlistenPromise = listen('dock-blur', handleBlur)
    return () => {
      void unlistenPromise.then((u) => u())
    }
  }, [activePanel, contextMenu, settings.closeOnOutsideClick])

  // Escape or F23 (remapped Win key) closes any open HUD panel and restores previous window focus
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' || e.key === 'F23' || e.code === 'F23' || e.keyCode === 134) {
        e.preventDefault()
        setActivePanel(null)
        setContextMenu(null)
        setHovered(null)
        void invoke('restore_prev_focus').catch(() => {})
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  const openPanel = useCallback((panel: ActivePanel) => {
    panelOpenedAtRef.current = Date.now()
    setContextMenu(null)
    setHovered(null)
    setActivePanel((prev) => (prev === panel ? null : panel))
  }, [])

  const clearHoverTimer = () => {
    if (hoverTimerRef.current) {
      window.clearTimeout(hoverTimerRef.current)
      hoverTimerRef.current = null
    }
  }

  const scheduleHoverClose = () => {
    clearHoverTimer()
    hoverTimerRef.current = window.setTimeout(() => {
      setHovered(null)
    }, 180)
  }

  const computeOffsetFromCenter = (el: HTMLElement): number => {
    const rect = el.getBoundingClientRect()
    const iconCenter = rect.left + rect.width / 2
    const winCenter = window.innerWidth / 2
    return Math.round(iconCenter - winCenter)
  }

  const handleDockItemClick = (
    e: React.MouseEvent<HTMLButtonElement>,
    entry: DockEntry,
  ) => {
    if (Date.now() < suppressClickUntilRef.current) {
      e.preventDefault()
      return
    }
    setActivePanel(null)
    setContextMenu(null)
    const forceNew = e.shiftKey && !e.ctrlKey
    const asAdmin = e.ctrlKey && e.shiftKey

    if (entry.windows.length === 0 || forceNew || asAdmin) {
      if (entry.launchPath) {
        recordAppLaunch(entry.launchPath)
        triggerLaunchPulse(entry.id)
        void invoke('launch_app', { path: entry.launchPath, asAdmin }).catch(() => {})
      }
      return
    }
    if (entry.windows.length === 1) {
      void invoke('focus_or_toggle_window', { hwnd: entry.windows[0].hwnd }).catch(() => {})
      setHovered(null)
      return
    }
    // Multiple windows: cycle to next non-focused window, or focus first
    const focusedIdx = entry.windows.findIndex((w) => w.is_focused)
    const nextWin =
      focusedIdx >= 0
        ? entry.windows[(focusedIdx + 1) % entry.windows.length]
        : entry.windows[0]
    void invoke('focus_window', { hwnd: nextWin.hwnd }).catch(() => {})
  }

  const handleCaptureGuard = useCallback((capturing: boolean) => {
    captureGuardRef.current = capturing
  }, [])

  const handleDockItemQuickKill = (
    e: React.MouseEvent<HTMLButtonElement>,
    entry: DockEntry,
  ) => {
    if (!settings.quickKillEnabled) return
    if (e.button !== settings.quickKillButton) return
    e.preventDefault()
    e.stopPropagation()
    if (entry.windows.length === 0) return
    const pids = entry.windows.map((w) => w.pid)
    void invoke('kill_process', { pids }).catch(() => {})
    setHovered(null)
    setContextMenu(null)
  }

  const handleDockItemContextMenu = (
    e: React.MouseEvent<HTMLButtonElement>,
    entry: DockEntry,
  ) => {
    if (settings.quickKillEnabled && settings.quickKillButton === 2) {
      handleDockItemQuickKill(e, entry)
      return
    }
    e.preventDefault()
    e.stopPropagation()
    if (dragState) return
    panelOpenedAtRef.current = Date.now()
    setActivePanel(null)
    setHovered(null)
    const offsetX = computeOffsetFromCenter(e.currentTarget)
    setContextMenu({
      entry,
      offsetX,
    })
  }

  const startDockItemDrag = useCallback(
    (
      e: React.PointerEvent<HTMLButtonElement>,
      entry: DockEntry,
      kind: 'pinned' | 'running',
      fromIndex: number,
    ) => {
      if (e.button !== 0) return
      if (kind === 'running' && !entry.launchPath) return

      const targetEl = e.currentTarget
      const pointerId = e.pointerId
      const startX = e.clientX
      const stepPx = dims.btn + 4 // icon width + gap-1 (4px)
      const pinnedCount = pinnedEntries.length
      let dragging = false
      let latestTarget: number | null = kind === 'pinned' ? fromIndex : null

      const computeDrag = (clientX: number): { offsetX: number; targetIndex: number | null } => {
        const rawDelta = clientX - startX
        if (kind === 'pinned') {
          const minDelta = -fromIndex * stepPx
          const maxDelta = (pinnedCount - 1 - fromIndex) * stepPx
          // Gentle rubber-band resistance past the edges of the pinned section
          const clamped =
            rawDelta < minDelta
              ? minDelta + (rawDelta - minDelta) * 0.22
              : rawDelta > maxDelta
                ? maxDelta + (rawDelta - maxDelta) * 0.22
                : rawDelta
          const targetIdx = Math.max(
            0,
            Math.min(pinnedCount - 1, Math.round(fromIndex + rawDelta / stepPx)),
          )
          return { offsetX: clamped, targetIndex: targetIdx }
        }

        // Running (unpinned) app: allow dragging left into the pinned zone to pin at exact slot
        const pinnedRect = pinnedRowRef.current?.getBoundingClientRect()
        if (pinnedRect && clientX <= pinnedRect.right + stepPx * 0.55) {
          const relX = clientX - pinnedRect.left
          const insertIdx = Math.max(0, Math.min(pinnedCount, Math.round(relX / stepPx)))
          return { offsetX: rawDelta, targetIndex: insertIdx }
        }
        return { offsetX: rawDelta, targetIndex: null }
      }

      const onPointerMove = (ev: PointerEvent) => {
        const delta = ev.clientX - startX
        if (!dragging) {
          if (Math.abs(delta) < 6) return
          dragging = true
          try {
            targetEl.setPointerCapture(pointerId)
          } catch {
            // Ignore capture errors if pointer already lifted
          }
          clearHoverTimer()
          setHovered(null)
          setHoveredDockId(null)
          setContextMenu(null)
          setActivePanel(null)
        }

        const { offsetX, targetIndex } = computeDrag(ev.clientX)
        latestTarget = targetIndex
        setDragState({
          id: entry.id,
          kind,
          fromIndex,
          targetIndex,
          offsetX,
          entry,
        })
      }

      const finishDrag = () => {
        window.removeEventListener('pointermove', onPointerMove)
        window.removeEventListener('pointerup', finishDrag)
        window.removeEventListener('pointercancel', finishDrag)
        try {
          if (targetEl.hasPointerCapture(pointerId)) {
            targetEl.releasePointerCapture(pointerId)
          }
        } catch {
          // Ignore
        }

        if (!dragging) return
        suppressClickUntilRef.current = Date.now() + 280

        const didReorder =
          (kind === 'pinned' && latestTarget !== null && latestTarget !== fromIndex) ||
          (kind === 'running' && latestTarget !== null)

        if (didReorder) {
          setSnapResetX(true)
          if (kind === 'pinned' && latestTarget !== null) {
            movePinnedToIndex(entry.id, latestTarget)
          } else if (kind === 'running' && latestTarget !== null) {
            pinAppAt(
              {
                id: entry.id,
                name: entry.name,
                launch_path: entry.launchPath,
                exe_path: entry.exePath,
                icon: entry.icon,
              },
              latestTarget,
            )
          }
          setDragState(null)
          window.requestAnimationFrame(() => {
            window.requestAnimationFrame(() => setSnapResetX(false))
          })
        } else {
          setDragState(null)
        }
      }

      window.addEventListener('pointermove', onPointerMove)
      window.addEventListener('pointerup', finishDrag)
      window.addEventListener('pointercancel', finishDrag)
    },
    [dims.btn, pinnedEntries.length, movePinnedToIndex, pinAppAt],
  )

  const handleVolumeWheel = (e: React.WheelEvent) => {
    e.preventDefault()
    const delta = e.deltaY < 0 ? 4 : -4
    const next = Math.max(0, Math.min(100, audio.volume + delta))
    setAudio((prev) => ({ ...prev, volume: next, muted: next === 0 ? prev.muted : false }))
    void invoke('set_master_volume', { level: next }).catch(() => {})

    setVolToast(`${next}%`)
    if (volToastTimerRef.current) window.clearTimeout(volToastTimerRef.current)
    volToastTimerRef.current = window.setTimeout(() => setVolToast(null), 1100)
  }

  const handleMasterVolumeChange = (level: number) => {
    setAudio((prev) => ({ ...prev, volume: level, muted: false }))
    void invoke('set_master_volume', { level }).catch(() => {})
  }

  const handleToggleMute = async () => {
    try {
      const nextMuted = await invoke<boolean>('toggle_master_mute')
      setAudio((prev) => ({ ...prev, muted: nextMuted }))
    } catch {
      // Ignore
    }
  }

  const mouseMoveRafRef = useRef<number | null>(null)
  const onDockMouseMove = (e: React.MouseEvent<HTMLDivElement>) => {
    const clientX = e.clientX
    const clientY = e.clientY
    if (mouseMoveRafRef.current !== null) return
    mouseMoveRafRef.current = window.requestAnimationFrame(() => {
      mouseMoveRafRef.current = null
      const el = dockRef.current
      if (!el) return
      const rect = el.getBoundingClientRect()
      el.style.setProperty('--mx', `${Math.round(clientX - rect.left)}px`)
      el.style.setProperty('--my', `${Math.round(clientY - rect.top)}px`)
    })
  }

  const VolumeGlyph =
    audio.muted || audio.volume === 0
      ? VolumeX
      : audio.volume < 45
        ? Volume1
        : Volume2

  const launcherHotkeyBadge =
    settings.launcherHotkey === 'alt_space'
      ? 'Alt+Esp'
      : settings.launcherHotkey === 'ctrl_space'
        ? 'Ctrl+Esp'
        : settings.launcherHotkey === 'alt_q'
          ? 'Alt+Q'
          : undefined

  const hoverVisible =
    !activePanel &&
    !contextMenu &&
    dockVisible &&
    Boolean(hovered) &&
    settings.showHoverLabels &&
    (hovered?.kind === 'utility' || Boolean(hoveredEntry))

  const isHoverWindowCard =
    hovered?.kind === 'entry' && Boolean(hoveredEntry) && hoveredEntry!.windows.length > 0

  return (
    <div
      onContextMenu={(e) => e.preventDefault()}
      className="relative flex h-full w-full flex-col items-center justify-end pb-[10px]"
    >
      {/* ---- Floating HUD Popovers & Panels (pixel-accurately anchored above the island) ---- */}
      <div className="pointer-events-none relative mb-3 h-0 w-full">
        <AnimatePresence>
          {/* Unified Single-Vessel Morphing Panel (Launcher <-> Audio <-> Settings) */}
          {activePanel && (
            <motion.div
              key="active-hud-stage"
              initial={{ opacity: 0, y: 18, scaleX: 0.76, scaleY: 0.68, x: activePanelOffsetX }}
              animate={{ opacity: 1, y: 0, scaleX: 1, scaleY: 1, x: activePanelOffsetX }}
              exit={{ opacity: 0, y: 14, scaleX: 0.82, scaleY: 0.72 }}
              transition={{
                opacity: { duration: 0.14 },
                x: panelMorphSpring,
                y: panelMorphSpring,
                scaleX: panelMorphSpring,
                scaleY: panelMorphSpring,
              }}
              style={{ transformOrigin: '0% 100%' }}
              className="absolute bottom-0 left-1/2 w-0"
            >
              <div className="flex items-end justify-center gap-2.5">
                <motion.div
                  layout="size"
                  transition={{ layout: panelMorphSpring }}
                  style={{ borderRadius: 26 }}
                  className="optical-glass-island pointer-events-auto relative shrink-0 overflow-hidden text-white"
                >
                  <div className="glass-grain" />
                  <AnimatePresence mode="wait" initial={false}>
                    <motion.div
                      key={activePanel}
                      initial={{ opacity: 0, y: 5 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ duration: 0.11, ease: 'easeOut' }}
                    >
                      <Suspense fallback={null}>
                      {activePanel === 'launcher' && (
                        <LauncherPanel
                          openWindows={windows}
                          pinnedIds={pinnedIds}
                          onLaunchApp={(path, options) => {
                            const matchedPinned = pinnedEntries.find(
                              (p) =>
                                p.launchPath.toLowerCase() === path.toLowerCase() ||
                                p.id.toLowerCase() === path.toLowerCase(),
                            )
                            if (matchedPinned) triggerLaunchPulse(matchedPinned.id)
                            void invoke('launch_app', {
                              path,
                              asAdmin: options?.asAdmin ?? false,
                            }).catch(() => {})
                          }}
                          onFocusWindow={(hwnd) =>
                            void invoke('focus_window', { hwnd }).catch(() => {})
                          }
                          onPinApp={(app: PinnedApp) => pinApp(app)}
                          onUnpinApp={unpinApp}
                          onClose={closeActivePanel}
                          onCaptureGuard={handleCaptureGuard}
                        />
                      )}

                      {activePanel === 'settings' && (
                        <SettingsPanel
                          settings={settings}
                          entries={allEntries}
                          customIcons={customIcons}
                          onSetCustomIcon={setCustomIcon}
                          onRemoveCustomIcon={removeCustomIcon}
                          onUpdate={updateSetting}
                          onReset={resetSettings}
                          onReimportPinned={() => void reimportWindowsPinned()}
                          onClose={closeActivePanel}
                          onCaptureGuard={handleCaptureGuard}
                        />
                      )}

                      {activePanel === 'audio' && (
                        <AudioPanel
                          audio={audio}
                          onVolumeChange={handleMasterVolumeChange}
                          onToggleMute={() => void handleToggleMute()}
                          onRefresh={() => void refreshAudio()}
                          onClose={closeActivePanel}
                        />
                      )}
                      </Suspense>
                    </motion.div>
                  </AnimatePresence>
                </motion.div>

                <AnimatePresence mode="popLayout">
                  {activePanel === 'launcher' &&
                    settings.showPhoneLink &&
                    phoneLink?.available && (
                      <div key="phone-link-satellite" className="pointer-events-auto shrink-0">
                        <Suspense fallback={null}>
                          <PhoneLinkCard
                            phoneLink={phoneLink}
                            jellyPreset={settings.jellyPreset}
                            onClose={closeActivePanel}
                          />
                        </Suspense>
                      </div>
                    )}
                </AnimatePresence>
              </div>
            </motion.div>
          )}

          {/* Optical Glass Right-Click Context Menu */}
          {!activePanel && contextMenu && (
            <div
              key={`ctx-wrap-${contextMenu.entry.id}`}
              className="pointer-events-auto absolute bottom-0 -translate-x-1/2"
              style={{ left: `calc(50% + ${contextMenu.offsetX}px)` }}
            >
              <motion.div
                initial={{ opacity: 0, y: 10, scale: 0.94 }}
                animate={{ opacity: 1, y: 0, scale: 1 }}
                exit={{ opacity: 0, y: 8, scale: 0.94 }}
                transition={{ type: 'spring', stiffness: 420, damping: 26 }}
                className="optical-glass-island w-[206px] overflow-hidden rounded-2xl p-1.5 text-white"
              >
                <div className="glass-grain" />
                <div className="relative z-10 space-y-0.5">
                  <div className="truncate px-2.5 py-1 font-display text-[11px] font-semibold text-white/60">
                    {contextMenu.entry.name}
                  </div>

                  {contextMenu.entry.launchPath && (
                    <>
                      <ContextMenuItem
                        icon={<Plus className="h-3.5 w-3.5" />}
                        label={contextMenu.entry.windows.length > 0 ? 'Nueva ventana' : 'Abrir'}
                        onClick={() => {
                          recordAppLaunch(contextMenu.entry.launchPath)
                          triggerLaunchPulse(contextMenu.entry.id)
                          void invoke('launch_app', { path: contextMenu.entry.launchPath }).catch(
                            () => {},
                          )
                          setContextMenu(null)
                        }}
                      />
                      {!contextMenu.entry.launchPath.toLowerCase().startsWith('shell:') &&
                        !contextMenu.entry.launchPath.toLowerCase().endsWith('.url') && (
                          <>
                            <ContextMenuItem
                              icon={<Shield className="h-3.5 w-3.5 text-amber-300/90" />}
                              label="Ejecutar como admin."
                              onClick={() => {
                                recordAppLaunch(contextMenu.entry.launchPath)
                                triggerLaunchPulse(contextMenu.entry.id)
                                void invoke('launch_app', {
                                  path: contextMenu.entry.launchPath,
                                  asAdmin: true,
                                }).catch(() => {})
                                setContextMenu(null)
                              }}
                            />
                            <ContextMenuItem
                              icon={<FolderOpen className="h-3.5 w-3.5" />}
                              label="Abrir ubicación"
                              onClick={() => {
                                void invoke('open_app_location', {
                                  path: contextMenu.entry.exePath || contextMenu.entry.launchPath,
                                }).catch(() => {})
                                setContextMenu(null)
                              }}
                            />
                          </>
                        )}
                    </>
                  )}

                  {contextMenu.entry.pinned ? (
                    <>
                      <ContextMenuItem
                        icon={<PinOff className="h-3.5 w-3.5" />}
                        label="Desanclar del dock"
                        onClick={() => {
                          unpinApp(contextMenu.entry.id)
                          setContextMenu(null)
                        }}
                      />
                    </>
                  ) : (
                    contextMenu.entry.launchPath && (
                      <ContextMenuItem
                        icon={<Pin className="h-3.5 w-3.5" />}
                        label="Anclar al dock"
                        onClick={() => {
                          pinApp({
                            id: contextMenu.entry.id,
                            name: contextMenu.entry.name,
                            launch_path: contextMenu.entry.launchPath,
                            exe_path: contextMenu.entry.exePath,
                            icon: contextMenu.entry.icon,
                          })
                          setContextMenu(null)
                        }}
                      />
                    )
                  )}

                  {contextMenu.entry.windows.length > 0 && (
                    <>
                      <ContextMenuItem
                        icon={<X className="h-3.5 w-3.5" />}
                        label={
                          contextMenu.entry.windows.length > 1
                            ? `Cerrar (${contextMenu.entry.windows.length}) ventanas`
                            : 'Cerrar ventana'
                        }
                        danger
                        onClick={() => {
                          for (const w of contextMenu.entry.windows) {
                            void invoke('close_window', { hwnd: w.hwnd }).catch(() => {})
                          }
                          setContextMenu(null)
                        }}
                      />
                      <ContextMenuItem
                        icon={<OctagonX className="h-3.5 w-3.5" />}
                        label="Finalizar tarea"
                        danger
                        onClick={() => {
                          const pids = contextMenu.entry.windows.map((w) => w.pid)
                          void invoke('kill_process', { pids }).catch(() => {})
                          setContextMenu(null)
                        }}
                      />
                    </>
                  )}
                </div>
              </motion.div>
            </div>
          )}

          {/* Hover Tooltip / Window Switcher Popover — single-block liquid-morphing HUD gliding across dock items */}
          {hoverVisible && hovered && (
            <HoverMorphPopover
              key="hover-popover-glider"
              contentKey={`${hovered.id}-${isHoverWindowCard ? 'card' : 'pill'}`}
              offsetX={hovered.offsetX}
              isWindowCard={isHoverWindowCard}
              jellyPreset={settings.jellyPreset}
              onMouseEnter={clearHoverTimer}
              onMouseLeave={scheduleHoverClose}
            >
              {hovered.kind === 'utility' ? (
                <div className="flex items-center gap-1.5">
                  <span className="font-display text-[11px] font-medium text-white/92">
                    {hovered.label}
                  </span>
                  {(hovered.id === 'volume'
                    ? audio.muted
                      ? 'Mute'
                      : `${audio.volume}%`
                    : hovered.id === 'dnd'
                      ? dnd.enabled
                        ? 'Activo'
                        : 'Off'
                      : hovered.sublabel) && (
                    <span className="font-mono-chip rounded-md bg-white/[0.08] px-1.5 py-[1px] text-[9.5px] tabular-nums text-white/60">
                      {hovered.id === 'volume'
                        ? audio.muted
                          ? 'Mute'
                          : `${audio.volume}%`
                        : hovered.id === 'dnd'
                          ? dnd.enabled
                            ? 'Activo'
                            : 'Off'
                          : hovered.sublabel}
                    </span>
                  )}
                </div>
              ) : hoveredEntry && hoveredEntry.windows.length === 0 ? (
                <span className="font-display text-[11px] font-medium text-white/90">
                  {hoveredEntry.name}
                </span>
              ) : hoveredEntry ? (
                <div className="space-y-1">
                  <div className="flex items-center justify-between px-1.5 pb-0.5">
                    <span className="font-display truncate text-[11px] font-semibold text-white/80">
                      {hoveredEntry.name}
                    </span>
                    {hoveredEntry.launchPath && (
                      <button
                        type="button"
                        title="Abrir nueva ventana"
                        onClick={() => {
                          void invoke('launch_app', {
                            path: hoveredEntry.launchPath,
                          }).catch(() => {})
                          setHovered(null)
                        }}
                        className="flex h-5 w-5 cursor-pointer items-center justify-center rounded-md text-white/45 transition hover:bg-white/12 hover:text-white"
                      >
                        <Plus className="h-3 w-3" />
                      </button>
                    )}
                  </div>

                  <div className="nusa-scroll max-h-[192px] space-y-0.5 overflow-y-auto">
                    {hoveredEntry.windows.map((w) => (
                      <div
                        key={w.hwnd}
                        onClick={() => {
                          void invoke('focus_window', { hwnd: w.hwnd }).catch(() => {})
                          setHovered(null)
                        }}
                        className={`group flex cursor-pointer items-center gap-2 rounded-xl px-2 py-1.5 transition ${
                          w.is_focused
                            ? 'bg-white/14 text-white'
                            : 'text-white/80 hover:bg-white/[0.08] hover:text-white'
                        }`}
                      >
                        <span
                          className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                            w.is_focused
                              ? 'bg-[#34D399] shadow-[0_0_8px_rgba(52,211,153,0.85)]'
                              : w.is_minimized
                                ? 'bg-white/20'
                                : 'bg-white/55'
                          }`}
                        />
                        <span className="min-w-0 flex-1 truncate text-[11px] font-medium">
                          {w.title}
                        </span>
                        <button
                          type="button"
                          title="Cerrar ventana"
                          onClick={(e) => {
                            e.stopPropagation()
                            void invoke('close_window', { hwnd: w.hwnd }).catch(() => {})
                          }}
                          className="flex h-5 w-5 shrink-0 cursor-pointer items-center justify-center rounded-md text-white/35 opacity-0 transition hover:bg-red-500/25 hover:text-red-200 group-hover:opacity-100"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      </div>
                    ))}
                  </div>
                </div>
              ) : null}
            </HoverMorphPopover>
          )}
        </AnimatePresence>
      </div>

      {/* ---- Main Floating Optical Glass Island ---- */}
      <LayoutGroup id="dock-halo">
        <motion.div
          ref={dockRef}
          layout
          initial={false}
          animate={{
            y: dockVisible ? 0 : 96,
            opacity: dockVisible ? 1 : 0,
            scale: dockVisible ? 1 : 0.94,
          }}
          transition={jellySpring}
          onMouseMove={onDockMouseMove}
          onMouseLeave={() => {
            setHoveredDockId(null)
            scheduleHoverClose()
          }}
          className="optical-glass-island relative flex max-w-[94vw] items-center gap-1.5 rounded-[24px] px-2.5 py-2 text-white"
        >
          <div className="glass-grain" />
          <div className="glass-glow" />

          {/* Launcher / Start Button */}
          <motion.button
            type="button"
            whileHover={{ y: -3, scale: 1.08 }}
            whileTap={{ scale: 0.9 }}
            transition={jellySpring}
            onClick={() => openPanel('launcher')}
            onMouseEnter={(e) => {
              clearHoverTimer()
              setHoveredDockId('__launcher__')
              if (!activePanel && !contextMenu) {
                setHovered({
                  kind: 'utility',
                  id: 'launcher',
                  label: 'Inicio',
                  sublabel: launcherHotkeyBadge,
                  offsetX: computeOffsetFromCenter(e.currentTarget),
                })
              }
            }}
            onMouseLeave={scheduleHoverClose}
            aria-label="Inicio y buscador"
            style={{ width: dims.btn, height: dims.btn, borderRadius: dims.radius }}
            className={`relative z-10 flex shrink-0 cursor-pointer items-center justify-center border transition-colors ${
              activePanel === 'launcher'
                ? 'border-white/30 bg-white text-[#0B0C10] shadow-[0_0_18px_rgba(255,255,255,0.3)]'
                : 'border-white/10 bg-white/[0.06] text-white/85 hover:text-white'
            }`}
          >
            {hoveredDockId === '__launcher__' && activePanel !== 'launcher' && (
              <motion.span
                layoutId="dock-hover-halo"
                transition={HALO_SPRING}
                style={{ borderRadius: dims.radius }}
                className="pointer-events-none absolute inset-0 border border-white/18 bg-white/[0.12] shadow-[inset_0_1px_0_rgba(255,255,255,0.24)]"
              />
            )}
            <LayoutGrid className="relative z-10 h-[18px] w-[18px]" />
          </motion.button>

          {/* Hairline divider after Launcher */}
          <div className="relative z-10 mx-0.5 h-6 w-px shrink-0 bg-white/12" />

          {/* Pinned Apps (drag horizontally to reorder smoothly) */}
          <div ref={pinnedRowRef} className="relative z-10 flex items-center gap-1">
            {pinnedEntries.map((entry, idx) => {
              const stepPx = dims.btn + 4
              const isDraggingThis = dragState?.kind === 'pinned' && dragState.id === entry.id
              let shiftX = 0
              if (dragState && !isDraggingThis && dragState.targetIndex !== null) {
                if (dragState.kind === 'pinned') {
                  if (
                    dragState.fromIndex < dragState.targetIndex &&
                    idx > dragState.fromIndex &&
                    idx <= dragState.targetIndex
                  ) {
                    shiftX = -stepPx
                  } else if (
                    dragState.fromIndex > dragState.targetIndex &&
                    idx >= dragState.targetIndex &&
                    idx < dragState.fromIndex
                  ) {
                    shiftX = stepPx
                  }
                } else if (dragState.kind === 'running' && idx >= dragState.targetIndex) {
                  shiftX = stepPx * 0.65
                }
              }

              return (
                <DockIconButton
                  key={entry.id}
                  entry={entry}
                  dims={dims}
                  spring={jellySpring}
                  isHovered={!dragState && hoveredDockId === entry.id}
                  isLaunching={launchingIds.has(entry.id)}
                  isDragging={isDraggingThis}
                  anyDragging={dragState !== null}
                  dragOffsetX={isDraggingThis ? dragState.offsetX : 0}
                  shiftX={shiftX}
                  snapResetX={snapResetX}
                  onPointerDown={(e) => startDockItemDrag(e, entry, 'pinned', idx)}
                  onMouseDown={(e) => {
                    if (
                      settings.quickKillEnabled &&
                      e.button === settings.quickKillButton &&
                      e.button !== 2
                    ) {
                      e.preventDefault()
                    }
                  }}
                  onAuxClick={(e) => handleDockItemQuickKill(e, entry)}
                  onClick={(e) => handleDockItemClick(e, entry)}
                  onContextMenu={(e) => handleDockItemContextMenu(e, entry)}
                  onMouseEnter={(el) => {
                    if (dragState) return
                    clearHoverTimer()
                    setHoveredDockId(entry.id)
                    if (!activePanel && !contextMenu) {
                      setHovered({
                        kind: 'entry',
                        id: `entry-${entry.id}`,
                        entryId: entry.id,
                        offsetX: computeOffsetFromCenter(el),
                      })
                    }
                  }}
                  onMouseLeave={scheduleHoverClose}
                />
              )
            })}
          </div>

          {/* Hairline divider before unpinned running apps */}
          {runningEntries.length > 0 && (
            <>
              <div className="relative z-10 mx-0.5 h-6 w-px shrink-0 bg-white/12" />
              <div className="relative z-10 flex items-center gap-1">
                <AnimatePresence initial={false}>
                  {runningEntries.map((entry, idx) => {
                    const isDraggingThis =
                      dragState?.kind === 'running' && dragState.id === entry.id
                    return (
                      <motion.div
                        key={entry.id}
                        layout={dragState ? false : true}
                        initial={{ opacity: 0, scale: 0.65, width: 0 }}
                        animate={{ opacity: 1, scale: 1, width: 'auto' }}
                        exit={{ opacity: 0, scale: 0.65, width: 0 }}
                        transition={jellySpring}
                      >
                        <DockIconButton
                          entry={entry}
                          dims={dims}
                          spring={jellySpring}
                          isHovered={!dragState && hoveredDockId === entry.id}
                          isLaunching={launchingIds.has(entry.id)}
                          isDragging={isDraggingThis}
                          anyDragging={dragState !== null}
                          dragOffsetX={isDraggingThis ? dragState.offsetX : 0}
                          shiftX={0}
                          snapResetX={snapResetX}
                          pinDropHighlight={
                            isDraggingThis && dragState?.targetIndex !== null
                          }
                          onPointerDown={(e) => startDockItemDrag(e, entry, 'running', idx)}
                          onMouseDown={(e) => {
                            if (
                              settings.quickKillEnabled &&
                              e.button === settings.quickKillButton &&
                              e.button !== 2
                            ) {
                              e.preventDefault()
                            }
                          }}
                          onAuxClick={(e) => handleDockItemQuickKill(e, entry)}
                          onClick={(e) => handleDockItemClick(e, entry)}
                          onContextMenu={(e) => handleDockItemContextMenu(e, entry)}
                          onMouseEnter={(el) => {
                            if (dragState) return
                            clearHoverTimer()
                            setHoveredDockId(entry.id)
                            if (!activePanel && !contextMenu) {
                              setHovered({
                                kind: 'entry',
                                id: `entry-${entry.id}`,
                                entryId: entry.id,
                                offsetX: computeOffsetFromCenter(el),
                              })
                            }
                          }}
                          onMouseLeave={scheduleHoverClose}
                        />
                      </motion.div>
                    )
                  })}
                </AnimatePresence>
              </div>
            </>
          )}

          {/* Right Quick-Action Controls */}
          <div className="relative z-10 mx-0.5 h-6 w-px shrink-0 bg-white/12" />

          <div className="relative z-10 flex items-center gap-1">
            {settings.showVolumeControl && (
              <div className="relative">
                <AnimatePresence>
                  {volToast && (!hoverVisible || hovered?.id !== 'volume') && (
                    <motion.div
                      initial={{ opacity: 0, y: 4, scale: 0.9 }}
                      animate={{ opacity: 1, y: 0, scale: 1 }}
                      exit={{ opacity: 0, y: 2 }}
                      className="pointer-events-none absolute -top-9 left-1/2 -translate-x-1/2 rounded-lg border border-white/15 bg-[#0B0C10]/90 px-2 py-0.5 font-mono-chip text-[10.5px] tabular-nums text-white shadow-lg backdrop-blur-md"
                    >
                      {volToast}
                    </motion.div>
                  )}
                </AnimatePresence>
                <motion.button
                  type="button"
                  whileHover={{ y: -2, scale: 1.08 }}
                  whileTap={{ scale: 0.9 }}
                  transition={jellySpring}
                  onWheel={handleVolumeWheel}
                  onClick={() => openPanel('audio')}
                  onMouseEnter={(e) => {
                    clearHoverTimer()
                    setHoveredDockId('__volume__')
                    if (!activePanel && !contextMenu) {
                      setHovered({
                        kind: 'utility',
                        id: 'volume',
                        label: 'Audio',
                        sublabel: audio.muted ? 'Mute' : `${audio.volume}%`,
                        offsetX: computeOffsetFromCenter(e.currentTarget),
                      })
                    }
                  }}
                  onMouseLeave={scheduleHoverClose}
                  aria-label={`Volumen: ${audio.muted ? 'Silenciado' : `${audio.volume}%`}`}
                  className={`relative flex h-9 w-9 cursor-pointer items-center justify-center rounded-xl transition-colors ${
                    activePanel === 'audio'
                      ? 'bg-white text-[#0B0C10]'
                      : audio.muted
                        ? 'bg-red-500/15 text-red-300 hover:bg-red-500/25'
                        : 'text-white/65 hover:text-white'
                  }`}
                >
                  {hoveredDockId === '__volume__' && activePanel !== 'audio' && (
                    <motion.span
                      layoutId="dock-hover-halo"
                      transition={HALO_SPRING}
                      style={{ borderRadius: 12 }}
                      className="pointer-events-none absolute inset-0 border border-white/16 bg-white/[0.11] shadow-[inset_0_1px_0_rgba(255,255,255,0.22)]"
                    />
                  )}
                  <VolumeGlyph className="relative z-10 h-4 w-4" />
                </motion.button>
              </div>
            )}

            {settings.showDndControl && (
              <div className="relative">
                <AnimatePresence>
                  {dndToast && (!hoverVisible || hovered?.id !== 'dnd') && (
                    <motion.div
                      initial={{ opacity: 0, y: 4, scale: 0.9 }}
                      animate={{ opacity: 1, y: 0, scale: 1 }}
                      exit={{ opacity: 0, y: 2 }}
                      className="pointer-events-none absolute -top-9 left-1/2 -translate-x-1/2 whitespace-nowrap rounded-lg border border-white/15 bg-[#0B0C10]/90 px-2 py-0.5 font-mono-chip text-[10.5px] text-white shadow-lg backdrop-blur-md"
                    >
                      {dndToast}
                    </motion.div>
                  )}
                </AnimatePresence>
                <motion.button
                  type="button"
                  whileHover={{ y: -2, scale: 1.08 }}
                  whileTap={{ scale: 0.9 }}
                  transition={jellySpring}
                  onClick={toggleDoNotDisturb}
                  onMouseEnter={(e) => {
                    clearHoverTimer()
                    setHoveredDockId('__dnd__')
                    if (!activePanel && !contextMenu) {
                      setHovered({
                        kind: 'utility',
                        id: 'dnd',
                        label: 'No molestar',
                        sublabel: dnd.enabled ? 'Activo' : 'Off',
                        offsetX: computeOffsetFromCenter(e.currentTarget),
                      })
                    }
                  }}
                  onMouseLeave={scheduleHoverClose}
                  aria-label={dnd.enabled ? 'Desactivar No molestar' : 'Activar No molestar'}
                  aria-pressed={dnd.enabled}
                  className={`relative flex h-9 w-9 cursor-pointer items-center justify-center rounded-xl transition-colors ${
                    dnd.enabled
                      ? 'border border-violet-400/35 bg-violet-500/22 text-violet-200 shadow-[0_0_16px_rgba(139,92,246,0.28)] hover:bg-violet-500/30'
                      : 'text-white/65 hover:text-white'
                  }`}
                >
                  {hoveredDockId === '__dnd__' && !dnd.enabled && (
                    <motion.span
                      layoutId="dock-hover-halo"
                      transition={HALO_SPRING}
                      style={{ borderRadius: 12 }}
                      className="pointer-events-none absolute inset-0 border border-white/16 bg-white/[0.11] shadow-[inset_0_1px_0_rgba(255,255,255,0.22)]"
                    />
                  )}
                  <Moon className={`relative z-10 h-4 w-4 ${dnd.enabled ? 'fill-current' : ''}`} />
                </motion.button>
              </div>
            )}

            {power.has_battery && (
              <div
                title={`Batería ${power.percent}%${power.charging ? ' (cargando)' : ''}`}
                className="flex h-9 items-center gap-1 rounded-xl border border-white/8 bg-white/[0.04] px-2 text-[10.5px] font-medium text-white/75"
              >
                {power.charging ? (
                  <BatteryCharging className="h-3.5 w-3.5 text-[#34D399]" />
                ) : (
                  <Battery
                    className={`h-3.5 w-3.5 ${
                      power.percent <= 20 ? 'text-red-400' : 'text-white/75'
                    }`}
                  />
                )}
                <span className="font-mono-chip tabular-nums">{power.percent}%</span>
              </div>
            )}

            <motion.button
              type="button"
              whileHover={{ scale: 1.1, rotate: 45 }}
              whileTap={{ scale: 0.88 }}
              transition={jellySpring}
              onClick={() => openPanel('settings')}
              onMouseEnter={(e) => {
                clearHoverTimer()
                setHoveredDockId('__settings__')
                if (!activePanel && !contextMenu) {
                  setHovered({
                    kind: 'utility',
                    id: 'settings',
                    label: 'Ajustes',
                    offsetX: computeOffsetFromCenter(e.currentTarget),
                  })
                }
              }}
              onMouseLeave={scheduleHoverClose}
              aria-label="Ajustes de Harbor"
              className={`relative flex h-9 w-9 cursor-pointer items-center justify-center rounded-xl transition-colors ${
                activePanel === 'settings'
                  ? 'bg-white text-[#0B0C10]'
                  : 'text-white/45 hover:text-white'
              }`}
            >
              {hoveredDockId === '__settings__' && activePanel !== 'settings' && (
                <motion.span
                  layoutId="dock-hover-halo"
                  transition={HALO_SPRING}
                  style={{ borderRadius: 12 }}
                  className="pointer-events-none absolute inset-0 border border-white/16 bg-white/[0.11] shadow-[inset_0_1px_0_rgba(255,255,255,0.22)]"
                />
              )}
              <Settings className="relative z-10 h-4 w-4" />
            </motion.button>
          </div>
        </motion.div>
      </LayoutGroup>
    </div>
  )
}

function DockIconButton({
  entry,
  dims,
  spring,
  isHovered,
  isLaunching,
  isDragging = false,
  anyDragging = false,
  dragOffsetX = 0,
  shiftX = 0,
  snapResetX = false,
  pinDropHighlight = false,
  onPointerDown,
  onMouseDown,
  onAuxClick,
  onClick,
  onContextMenu,
  onMouseEnter,
  onMouseLeave,
}: {
  entry: DockEntry
  dims: { btn: number; img: number; radius: number }
  spring: { type: 'spring'; stiffness: number; damping: number; mass: number }
  isHovered: boolean
  isLaunching: boolean
  isDragging?: boolean
  anyDragging?: boolean
  dragOffsetX?: number
  shiftX?: number
  snapResetX?: boolean
  pinDropHighlight?: boolean
  onPointerDown?: (e: React.PointerEvent<HTMLButtonElement>) => void
  onMouseDown?: (e: React.MouseEvent<HTMLButtonElement>) => void
  onAuxClick?: (e: React.MouseEvent<HTMLButtonElement>) => void
  onClick: (e: React.MouseEvent<HTMLButtonElement>) => void
  onContextMenu: (e: React.MouseEvent<HTMLButtonElement>) => void
  onMouseEnter: (el: HTMLButtonElement) => void
  onMouseLeave: () => void
}) {
  const winCount = entry.windows.length
  const isRunning = winCount > 0
  const showLaunchAnim = isLaunching && !isRunning

  return (
    <motion.button
      type="button"
      animate={
        isDragging
          ? { x: dragOffsetX, y: -7, scale: 1.14 }
          : { x: shiftX, y: 0, scale: 1 }
      }
      whileHover={anyDragging ? undefined : { y: -5, scale: 1.12 }}
      whileTap={anyDragging ? undefined : { scale: 0.9, y: 0 }}
      transition={
        isDragging
          ? { x: { duration: 0 }, y: spring, scale: spring }
          : snapResetX
            ? { x: { duration: 0 }, y: spring, scale: spring }
            : { x: REORDER_SPRING, y: spring, scale: spring }
      }
      onPointerDown={onPointerDown}
      onMouseDown={onMouseDown}
      onAuxClick={onAuxClick}
      onClick={onClick}
      onContextMenu={onContextMenu}
      onMouseEnter={(e) => onMouseEnter(e.currentTarget)}
      onMouseLeave={onMouseLeave}
      style={{
        width: dims.btn,
        height: dims.btn,
        borderRadius: dims.radius,
        zIndex: isDragging ? 30 : undefined,
      }}
      className={`group relative flex shrink-0 touch-none select-none items-center justify-center border transition-colors ${
        isDragging
          ? pinDropHighlight
            ? 'cursor-grabbing border-[#34D399]/55 bg-[#34D399]/18 shadow-[0_12px_26px_rgba(0,0,0,0.5),0_0_18px_rgba(52,211,153,0.32)]'
            : 'cursor-grabbing border-white/32 bg-white/18 shadow-[0_12px_26px_rgba(0,0,0,0.5),0_0_16px_rgba(255,255,255,0.2)]'
          : anyDragging
            ? 'cursor-grabbing border-transparent bg-transparent'
            : entry.isFocused
              ? 'cursor-pointer border-white/22 bg-white/14 shadow-[inset_0_1px_0_rgba(255,255,255,0.25)]'
              : isRunning
                ? 'cursor-pointer border-white/8 bg-white/[0.06]'
                : showLaunchAnim
                  ? 'cursor-pointer border-white/16 bg-white/[0.09]'
                  : 'cursor-pointer border-transparent bg-transparent'
      }`}
      aria-label={entry.name}
    >
      {isHovered && (
        <motion.span
          layoutId="dock-hover-halo"
          transition={HALO_SPRING}
          style={{ borderRadius: dims.radius }}
          className="pointer-events-none absolute inset-0 border border-white/16 bg-white/[0.11] shadow-[inset_0_1px_0_rgba(255,255,255,0.22)]"
        />
      )}
      <motion.div
        animate={showLaunchAnim ? { y: [0, -6, 0], scale: [1, 1.07, 1] } : { y: 0, scale: 1 }}
        transition={
          showLaunchAnim
            ? { duration: 0.65, repeat: Infinity, ease: 'easeInOut' }
            : { duration: 0.16 }
        }
        className="pointer-events-none relative z-10 flex items-center justify-center"
      >
        {entry.icon ? (
          <img
            src={entry.icon}
            alt={entry.name}
            draggable={false}
            style={{ width: dims.img, height: dims.img }}
            className="rounded-[7px] object-contain drop-shadow-[0_4px_10px_rgba(0,0,0,0.45)]"
          />
        ) : (
          <AppWindow className="h-5 w-5 text-white/75" />
        )}
      </motion.div>

      {/* Minimalist Focus / Open / Launching Indicator */}
      {isRunning ? (
        <div className="pointer-events-none absolute -bottom-[3px] flex items-center gap-[3px]">
          {entry.isFocused ? (
            <motion.span
              layoutId="dock-active-pill"
              transition={{ type: 'spring', stiffness: 460, damping: 28 }}
              className="h-[3px] w-4 rounded-full bg-white shadow-[0_0_8px_rgba(255,255,255,0.85)]"
            />
          ) : (
            Array.from({ length: Math.min(winCount, 3) }).map((_, i) => (
              <span
                key={i}
                className="h-[3px] w-[4px] rounded-full bg-white/55"
              />
            ))
          )}
        </div>
      ) : showLaunchAnim ? (
        <span className="pointer-events-none absolute -bottom-[3px] h-[3px] w-2.5 animate-pulse rounded-full bg-[#34D399] shadow-[0_0_8px_rgba(52,211,153,0.9)]" />
      ) : null}
    </motion.button>
  )
}

function HoverMorphPopover({
  contentKey,
  offsetX,
  isWindowCard,
  jellyPreset,
  onMouseEnter,
  onMouseLeave,
  children,
}: {
  contentKey: string
  offsetX: number
  isWindowCard: boolean
  jellyPreset: JellyPreset
  onMouseEnter: () => void
  onMouseLeave: () => void
  children: React.ReactNode
}) {
  const activeContentRef = useRef<HTMLDivElement | null>(null)
  const [size, setSize] = useState<{ w: number; h: number } | null>(null)

  const glideSpring = useMemo(() => getHoverGlideSpring(jellyPreset), [jellyPreset])
  const morphSpring = useMemo(() => getHoverMorphSpring(jellyPreset), [jellyPreset])

  const rawX = useMotionValue(offsetX)
  const smoothX = useSpring(rawX, glideSpring)
  useEffect(() => {
    rawX.set(offsetX)
  }, [offsetX, rawX])

  const xVel = useVelocity(smoothX)
  const jellyStrength =
    jellyPreset === 'extremo' ? 1.35 : jellyPreset === 'suave' ? 0.55 : 1.0

  const rawScaleX = useTransform(
    xVel,
    [-1600, 0, 1600],
    [1 + 0.12 * jellyStrength, 1, 1 + 0.12 * jellyStrength],
  )
  const rawScaleY = useTransform(
    xVel,
    [-1600, 0, 1600],
    [1 - 0.09 * jellyStrength, 1, 1 - 0.09 * jellyStrength],
  )
  const rawSkewX = useTransform(
    xVel,
    [-1600, 0, 1600],
    [4 * jellyStrength, 0, -4 * jellyStrength],
  )

  const jellyScaleX = useSpring(rawScaleX, { stiffness: 320, damping: 16, mass: 0.65 })
  const jellyScaleY = useSpring(rawScaleY, { stiffness: 320, damping: 16, mass: 0.65 })
  const jellySkewX = useSpring(rawSkewX, { stiffness: 300, damping: 18, mass: 0.65 })

  useLayoutEffect(() => {
    const el = activeContentRef.current
    if (!el) return

    const updateSize = () => {
      const w = Math.ceil(el.offsetWidth)
      const h = Math.ceil(el.offsetHeight)
      if (w > 0 && h > 0) {
        setSize((prev) => (prev && prev.w === w && prev.h === h ? prev : { w, h }))
      }
    }

    updateSize()

    const ro = new ResizeObserver(updateSize)
    ro.observe(el)
    return () => ro.disconnect()
  }, [contentKey])

  const targetBorderRadius = isWindowCard ? 18 : 12

  return (
    <motion.div
      initial={{ opacity: 0, y: 12, scale: 0.88 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: 8, scale: 0.9 }}
      transition={{
        opacity: { duration: 0.14, ease: 'easeOut' },
        y: glideSpring,
        scale: glideSpring,
      }}
      style={{ x: smoothX, transformOrigin: '0% 100%' }}
      className="absolute bottom-0 left-1/2 w-0"
    >
      <div className="flex items-end justify-center">
        <motion.div
          initial={false}
          animate={
            size
              ? { width: size.w, height: size.h, borderRadius: targetBorderRadius }
              : { borderRadius: targetBorderRadius }
          }
          transition={morphSpring}
          style={{
            scaleX: jellyScaleX,
            scaleY: jellyScaleY,
            skewX: jellySkewX,
            transformOrigin: '50% 100%',
          }}
          onMouseEnter={onMouseEnter}
          onMouseLeave={onMouseLeave}
          className={`optical-glass-island relative shrink-0 overflow-hidden text-white ${
            isWindowCard ? 'pointer-events-auto' : 'pointer-events-none'
          }`}
        >
          <div className="glass-grain" />
          <div className="relative z-10 flex h-full w-full items-end justify-center">
            <AnimatePresence mode="popLayout" initial={false}>
              <motion.div
                key={contentKey}
                ref={(node) => {
                  if (node) activeContentRef.current = node
                }}
                initial={{ opacity: 0, scale: 0.96 }}
                animate={{
                  opacity: 1,
                  scale: 1,
                  transition: { duration: 0.16, ease: [0.22, 1, 0.36, 1] },
                }}
                exit={{
                  opacity: 0,
                  scale: 0.96,
                  transition: { duration: 0.1, ease: 'easeOut' },
                }}
                className={
                  isWindowCard
                    ? 'w-[264px] shrink-0 p-2'
                    : 'w-max shrink-0 whitespace-nowrap px-2.5 py-1'
                }
              >
                {children}
              </motion.div>
            </AnimatePresence>
          </div>
        </motion.div>
      </div>
    </motion.div>
  )
}

function ContextMenuItem({
  icon,
  label,
  danger,
  onClick,
}: {
  icon: React.ReactNode
  label: string
  danger?: boolean
  onClick: () => void
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`flex w-full cursor-pointer items-center gap-2 rounded-xl px-2.5 py-1.5 text-left text-xs font-medium transition ${
        danger
          ? 'text-red-300 hover:bg-red-500/20'
          : 'text-white/85 hover:bg-white/12 hover:text-white'
      }`}
    >
      {icon}
      <span>{label}</span>
    </button>
  )
}

export default App
