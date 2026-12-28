import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { useCallback, useEffect, useState } from 'react'
import {
  DEFAULT_DOCK_SETTINGS,
  type DockSettings,
  type PinnedApp,
} from '../types'
import { readPersistentItem, writePersistentItem } from '../utils/persistentStore'

const SETTINGS_KEY = 'freedock.settings.v1'
const PINNED_KEY = 'freedock.pinned.v1'
const CUSTOM_ICONS_KEY = 'freedock.customIcons.v1'

function loadCustomIcons(): Record<string, string> {
  const parsed = readPersistentItem<unknown>(CUSTOM_ICONS_KEY)
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {}
  return parsed as Record<string, string>
}

function loadSettings(): DockSettings {
  const parsed = readPersistentItem<Partial<DockSettings>>(SETTINGS_KEY)
  if (!parsed || typeof parsed !== 'object') return DEFAULT_DOCK_SETTINGS
  return { ...DEFAULT_DOCK_SETTINGS, ...parsed }
}

function loadPinned(): PinnedApp[] | null {
  const parsed = readPersistentItem<unknown>(PINNED_KEY)
  return Array.isArray(parsed) ? (parsed as PinnedApp[]) : null
}

export function useDockSettings() {
  const [settings, setSettings] = useState<DockSettings>(loadSettings)
  const [pinned, setPinned] = useState<PinnedApp[]>(() => loadPinned() ?? [])
  const [customIcons, setCustomIcons] = useState<Record<string, string>>(loadCustomIcons)

  // First-run auto-import of Windows Taskbar pinned apps, OR refresh clean icons (no shortcut arrows)
  useEffect(() => {
    const existing = loadPinned()
    let active = true

    if (existing === null) {
      void invoke<PinnedApp[]>('get_windows_pinned_apps')
        .then((list) => {
          if (!active) return
          setPinned(list)
          writePersistentItem(PINNED_KEY, list)
        })
        .catch(() => {})
    } else if (existing.length > 0) {
      // Only fetch missing icons immediately; skip re-extracting already-cached icons at startup
      // so the dock renders instantaneously without saturating IPC/GDI on boot.
      const needsFetch = existing.some((item) => !item.icon)
      if (!needsFetch) {
        return () => {
          active = false
        }
      }
      const timer = window.setTimeout(() => {
        void Promise.all(
          existing.map(async (item) => {
            if (item.icon) return item
            const fresh =
              (item.launch_path
                ? await invoke<string | null>('get_app_icon', { path: item.launch_path }).catch(
                    () => null,
                  )
                : null) ??
              (item.exe_path
                ? await invoke<string | null>('get_app_icon', { path: item.exe_path }).catch(
                    () => null,
                  )
                : null)
            return fresh ? { ...item, icon: fresh } : item
          }),
        ).then((updated) => {
          if (!active) return
          setPinned(updated)
          writePersistentItem(PINNED_KEY, updated)
        })
      }, 400)
      return () => {
        active = false
        window.clearTimeout(timer)
      }
    }

    return () => {
      active = false
    }
  }, [])

  useEffect(() => {
    let active = true
    const syncAccent = () => {
      void invoke<{
        accent: string
        accentLight: string
        accentDark: string
        accentRgb: string
        accentLightRgb: string
      }>('get_windows_accent')
        .then((res) => {
          if (!active || !res) return
          const root = document.documentElement.style
          root.setProperty('--win-accent', res.accent)
          root.setProperty('--win-accent-light', res.accentLight)
          root.setProperty('--win-accent-dark', res.accentDark)
          root.setProperty('--win-accent-rgb', res.accentRgb)
          root.setProperty('--win-accent-light-rgb', res.accentLightRgb)
        })
        .catch(() => {})
    }
    syncAccent()
    const id = window.setInterval(syncAccent, 30_000)
    return () => {
      active = false
      window.clearInterval(id)
    }
  }, [])

  // Persist settings and sync with CSS + Rust backend
  useEffect(() => {
    writePersistentItem(SETTINGS_KEY, settings)

    const alpha = Math.max(0.65, Math.min(0.96, (settings.glassOpacity + 12) / 100))
    const deepAlpha = Math.min(0.98, alpha + 0.04)
    document.documentElement.style.setProperty('--glass-bg', `rgba(26, 29, 36, ${alpha})`)
    document.documentElement.style.setProperty('--glass-bg-deep', `rgba(22, 25, 31, ${deepAlpha})`)

    void invoke('set_smart_auto_hide', { enabled: settings.smartAutoHide }).catch(() => {})
    void invoke('set_auto_hide_fullscreen', { enabled: settings.autoHideFullscreen }).catch(() => {})
    void invoke('set_hide_native_taskbar', { hidden: settings.hideNativeTaskbar }).catch(() => {})
    void invoke('set_launcher_hotkey', { preset: settings.launcherHotkey }).catch(() => {})
  }, [settings])

  // Stay in sync if user restores/hides Windows taskbar from the system tray
  useEffect(() => {
    const unlistenPromise = listen<boolean>('native-taskbar-changed', (ev) => {
      setSettings((prev) =>
        prev.hideNativeTaskbar === ev.payload
          ? prev
          : { ...prev, hideNativeTaskbar: ev.payload },
      )
    })
    return () => {
      void unlistenPromise.then((u) => u())
    }
  }, [])

  const updateSetting = useCallback(
    <K extends keyof DockSettings>(key: K, value: DockSettings[K]) => {
      setSettings((prev) => ({ ...prev, [key]: value }))
    },
    [],
  )

  const resetSettings = useCallback(() => {
    setSettings(DEFAULT_DOCK_SETTINGS)
  }, [])

  const savePinned = useCallback((updater: (prev: PinnedApp[]) => PinnedApp[]) => {
    setPinned((prev) => {
      const next = updater(prev)
      writePersistentItem(PINNED_KEY, next)
      return next
    })
  }, [])

  const pinApp = useCallback(
    (app: PinnedApp) => {
      savePinned((prev) => {
        if (prev.some((p) => p.id === app.id)) return prev
        return [...prev, app]
      })
    },
    [savePinned],
  )

  const unpinApp = useCallback(
    (id: string) => {
      savePinned((prev) => prev.filter((p) => p.id !== id))
    },
    [savePinned],
  )

  const pinAppAt = useCallback(
    (app: PinnedApp, targetIndex: number) => {
      savePinned((prev) => {
        const existingIdx = prev.findIndex((p) => p.id === app.id)
        const copy = existingIdx >= 0 ? prev.filter((p) => p.id !== app.id) : [...prev]
        const clamped = Math.max(0, Math.min(copy.length, targetIndex))
        copy.splice(clamped, 0, app)
        return copy
      })
    },
    [savePinned],
  )

  const movePinnedToIndex = useCallback(
    (id: string, targetIndex: number) => {
      savePinned((prev) => {
        const idx = prev.findIndex((p) => p.id === id)
        if (idx < 0) return prev
        const clamped = Math.max(0, Math.min(prev.length - 1, targetIndex))
        if (clamped === idx) return prev
        const copy = [...prev]
        const [item] = copy.splice(idx, 1)
        copy.splice(clamped, 0, item)
        return copy
      })
    },
    [savePinned],
  )

  const movePinned = useCallback(
    (id: string, dir: -1 | 1) => {
      savePinned((prev) => {
        const idx = prev.findIndex((p) => p.id === id)
        if (idx < 0) return prev
        const target = idx + dir
        if (target < 0 || target >= prev.length) return prev
        const copy = [...prev]
        const [item] = copy.splice(idx, 1)
        copy.splice(target, 0, item)
        return copy
      })
    },
    [savePinned],
  )

  const reimportWindowsPinned = useCallback(async () => {
    try {
      const list = await invoke<PinnedApp[]>('get_windows_pinned_apps')
      savePinned(() => list)
    } catch {
      // Ignore
    }
  }, [savePinned])

  const setCustomIcon = useCallback((appId: string, dataUrl: string) => {
    const key = appId.toLowerCase()
    setCustomIcons((prev) => {
      const next = { ...prev, [key]: dataUrl }
      writePersistentItem(CUSTOM_ICONS_KEY, next)
      return next
    })
  }, [])

  const removeCustomIcon = useCallback((appId: string) => {
    const key = appId.toLowerCase()
    setCustomIcons((prev) => {
      if (!(key in prev)) return prev
      const next = { ...prev }
      delete next[key]
      writePersistentItem(CUSTOM_ICONS_KEY, next)
      return next
    })
  }, [])

  return {
    settings,
    updateSetting,
    resetSettings,
    pinned,
    pinApp,
    pinAppAt,
    unpinApp,
    movePinned,
    movePinnedToIndex,
    reimportWindowsPinned,
    customIcons,
    setCustomIcon,
    removeCustomIcon,
  }
}
