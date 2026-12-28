import { useCallback, useEffect, useRef, useState } from 'react'
import { readPersistentItem, writePersistentItem } from '../utils/persistentStore'

export type TimerStatus = 'idle' | 'running' | 'paused' | 'finished'
export type TimerMode = 'countdown' | 'stopwatch'
export type StopwatchStatus = 'idle' | 'running' | 'paused'

export interface TimerPreset {
  id: string
  label: string
  caption: string
  seconds: number
}

export const TIMER_PRESETS: TimerPreset[] = [
  { id: '5m', label: '5 min', caption: 'Pausa', seconds: 300 },
  { id: '15m', label: '15 min', caption: 'Descanso', seconds: 900 },
  { id: '25m', label: '25 min', caption: 'Pomodoro', seconds: 1500 },
  { id: '45m', label: '45 min', caption: 'Bloque', seconds: 2700 },
  { id: '60m', label: '60 min', caption: '1 hora', seconds: 3600 },
]

const PRESETS_STORAGE_KEY = 'zenith.timerPresets.v1'

export function formatPresetLabel(seconds: number): string {
  const s = Math.max(1, Math.round(seconds))
  const h = Math.floor(s / 3600)
  const m = Math.floor((s % 3600) / 60)
  const rem = s % 60
  if (h > 0 && m > 0) return `${h}h ${m}m`
  if (h > 0) return `${h}h`
  if (m > 0 && rem > 0) return `${m}m ${rem}s`
  if (m > 0) return `${m} min`
  return `${rem}s`
}

function loadSavedPresets(): TimerPreset[] {
  const parsed = readPersistentItem<unknown>(PRESETS_STORAGE_KEY)
  if (!Array.isArray(parsed) || parsed.length === 0) return TIMER_PRESETS
  const valid = parsed.filter(
    (p): p is TimerPreset =>
      Boolean(p) &&
      typeof p === 'object' &&
      typeof (p as TimerPreset).id === 'string' &&
      typeof (p as TimerPreset).caption === 'string' &&
      typeof (p as TimerPreset).seconds === 'number' &&
      (p as TimerPreset).seconds > 0,
  )
  return valid.length > 0 ? valid : TIMER_PRESETS
}

export function formatCountdown(ms: number): string {
  const totalSecs = Math.ceil(Math.max(0, ms) / 1000)
  const h = Math.floor(totalSecs / 3600)
  const m = Math.floor((totalSecs % 3600) / 60)
  const s = totalSecs % 60
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
  }
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
}

export function formatStopwatch(ms: number): { main: string; centis: string } {
  const clamped = Math.max(0, Math.floor(ms))
  const totalSecs = Math.floor(clamped / 1000)
  const centis = Math.floor((clamped % 1000) / 10)
  const h = Math.floor(totalSecs / 3600)
  const m = Math.floor((totalSecs % 3600) / 60)
  const s = totalSecs % 60
  const main =
    h > 0
      ? `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
      : `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
  return { main, centis: String(centis).padStart(2, '0') }
}

export function useTimers(onComplete?: () => void, highPrecisionStopwatch = false) {
  const [mode, setMode] = useState<TimerMode>('countdown')
  const [presets, setPresets] = useState<TimerPreset[]>(loadSavedPresets)

  // Countdown state
  const defaultPreset = presets[2] ?? presets[0] ?? TIMER_PRESETS[0]
  const defaultMs = defaultPreset.seconds * 1000
  const [status, setStatus] = useState<TimerStatus>('idle')
  const [totalMs, setTotalMs] = useState<number>(defaultMs)
  const [remainingMs, setRemainingMs] = useState<number>(defaultMs)
  const [activePresetId, setActivePresetId] = useState<string | null>(defaultPreset.id)
  const [label, setLabel] = useState<string>(defaultPreset.caption)
  const [endAtMs, setEndAtMs] = useState<number | null>(null)

  // Stopwatch state
  const [stopwatchStatus, setStopwatchStatus] = useState<StopwatchStatus>('idle')
  const [stopwatchElapsedMs, setStopwatchElapsedMs] = useState<number>(0)
  const [stopwatchLaps, setStopwatchLaps] = useState<number[]>([])
  const swStartEpochRef = useRef<number | null>(null)
  const swAccumulatedRef = useRef<number>(0)

  const onCompleteRef = useRef(onComplete)
  onCompleteRef.current = onComplete

  const endAtRef = useRef<number | null>(endAtMs)
  endAtRef.current = endAtMs

  useEffect(() => {
    writePersistentItem(PRESETS_STORAGE_KEY, presets)
  }, [presets])

  // Countdown tick
  useEffect(() => {
    if (status !== 'running' || endAtMs === null) return

    const tick = () => {
      const target = endAtRef.current
      if (target === null) return
      const next = Math.max(0, target - Date.now())
      setRemainingMs(next)
      if (next <= 0) {
        endAtRef.current = null
        setEndAtMs(null)
        setStatus('finished')
        onCompleteRef.current?.()
      }
    }

    tick()
    const id = window.setInterval(tick, 500)
    return () => window.clearInterval(id)
  }, [status, endAtMs])

  // Stopwatch tick (1Hz when collapsed/idle-tab, 25Hz only when stopwatch tab is actively visible)
  useEffect(() => {
    if (stopwatchStatus !== 'running') return
    const tick = () => {
      if (swStartEpochRef.current === null) return
      setStopwatchElapsedMs(swAccumulatedRef.current + (Date.now() - swStartEpochRef.current))
    }
    tick()
    const intervalMs = highPrecisionStopwatch && mode === 'stopwatch' ? 40 : 1000
    const id = window.setInterval(tick, intervalMs)
    return () => window.clearInterval(id)
  }, [stopwatchStatus, highPrecisionStopwatch, mode])

  const start = useCallback(() => {
    const ms = remainingMs > 0 && status !== 'finished' ? remainingMs : totalMs
    if (ms <= 0) return
    const nextEnd = Date.now() + ms
    endAtRef.current = nextEnd
    setRemainingMs(ms)
    setEndAtMs(nextEnd)
    setStatus('running')
  }, [remainingMs, totalMs, status])

  const pause = useCallback(() => {
    if (status !== 'running') return
    const exact =
      endAtRef.current !== null ? Math.max(0, endAtRef.current - Date.now()) : remainingMs
    endAtRef.current = null
    setEndAtMs(null)
    setRemainingMs(exact)
    setStatus('paused')
  }, [status, remainingMs])

  const togglePlayPause = useCallback(() => {
    if (status === 'running') {
      pause()
    } else {
      start()
    }
  }, [status, pause, start])

  const stop = useCallback(() => {
    endAtRef.current = null
    setEndAtMs(null)
    setRemainingMs(totalMs)
    setStatus('idle')
  }, [totalMs])

  const restart = useCallback(() => {
    if (totalMs <= 0) return
    const nextEnd = Date.now() + totalMs
    endAtRef.current = nextEnd
    setRemainingMs(totalMs)
    setEndAtMs(nextEnd)
    setStatus('running')
  }, [totalMs])

  const addSeconds = useCallback(
    (deltaSecs: number) => {
      const addMs = deltaSecs * 1000
      if (addMs <= 0) return
      if (status === 'finished') {
        const nextTotal = addMs
        const nextEnd = Date.now() + nextTotal
        endAtRef.current = nextEnd
        setTotalMs(nextTotal)
        setRemainingMs(nextTotal)
        setEndAtMs(nextEnd)
        setStatus('running')
        return
      }
      setTotalMs((prev) => prev + addMs)
      if (status === 'running' && endAtRef.current !== null) {
        const nextEnd = endAtRef.current + addMs
        endAtRef.current = nextEnd
        setEndAtMs(nextEnd)
        setRemainingMs(Math.max(0, nextEnd - Date.now()))
      } else {
        setRemainingMs((prev) => prev + addMs)
      }
    },
    [status],
  )

  const setDurationSeconds = useCallback((seconds: number) => {
    const clamped = Math.max(1, Math.min(86399, Math.round(seconds)))
    const ms = clamped * 1000
    endAtRef.current = null
    setEndAtMs(null)
    setActivePresetId(null)
    setLabel('Personalizado')
    setTotalMs(ms)
    setRemainingMs(ms)
    setStatus('idle')
  }, [])

  const selectPreset = useCallback((preset: TimerPreset, autoStart = false) => {
    const ms = preset.seconds * 1000
    setActivePresetId(preset.id)
    setLabel(preset.caption)
    setTotalMs(ms)
    setRemainingMs(ms)
    if (autoStart) {
      const nextEnd = Date.now() + ms
      endAtRef.current = nextEnd
      setEndAtMs(nextEnd)
      setStatus('running')
    } else {
      endAtRef.current = null
      setEndAtMs(null)
      setStatus('idle')
    }
  }, [])

  const startCustom = useCallback((seconds: number, customLabel?: string) => {
    const clamped = Math.max(1, Math.min(86399, Math.round(seconds)))
    const ms = clamped * 1000
    const nextEnd = Date.now() + ms
    endAtRef.current = nextEnd
    setActivePresetId(null)
    setLabel(customLabel?.trim() || 'Personalizado')
    setTotalMs(ms)
    setRemainingMs(ms)
    setEndAtMs(nextEnd)
    setStatus('running')
  }, [])

  const addPreset = useCallback((caption: string, seconds: number) => {
    const clamped = Math.max(1, Math.min(86399, Math.round(seconds)))
    const cleanCaption = caption.trim() || formatPresetLabel(clamped)
    const next: TimerPreset = {
      id: `custom-${Date.now()}`,
      label: formatPresetLabel(clamped),
      caption: cleanCaption,
      seconds: clamped,
    }
    setPresets((prev) => [...prev, next])
    setActivePresetId(next.id)
    setLabel(next.caption)
  }, [])

  const removePreset = useCallback((id: string) => {
    setPresets((prev) => {
      const filtered = prev.filter((p) => p.id !== id)
      return filtered.length > 0 ? filtered : TIMER_PRESETS
    })
    setActivePresetId((cur) => (cur === id ? null : cur))
  }, [])

  const dismissFinished = useCallback(() => {
    endAtRef.current = null
    setEndAtMs(null)
    setRemainingMs(totalMs)
    setStatus('idle')
  }, [totalMs])

  // Stopwatch controls
  const toggleStopwatch = useCallback(() => {
    if (stopwatchStatus === 'running') {
      if (swStartEpochRef.current !== null) {
        swAccumulatedRef.current += Date.now() - swStartEpochRef.current
        setStopwatchElapsedMs(swAccumulatedRef.current)
      }
      swStartEpochRef.current = null
      setStopwatchStatus('paused')
    } else {
      swStartEpochRef.current = Date.now()
      setStopwatchStatus('running')
    }
  }, [stopwatchStatus])

  const resetStopwatch = useCallback(() => {
    swStartEpochRef.current = null
    swAccumulatedRef.current = 0
    setStopwatchElapsedMs(0)
    setStopwatchLaps([])
    setStopwatchStatus('idle')
  }, [])

  const recordStopwatchLap = useCallback(() => {
    if (stopwatchStatus === 'idle') return
    const current =
      stopwatchStatus === 'running' && swStartEpochRef.current !== null
        ? swAccumulatedRef.current + (Date.now() - swStartEpochRef.current)
        : swAccumulatedRef.current
    setStopwatchLaps((prev) => [current, ...prev].slice(0, 20))
  }, [stopwatchStatus])

  return {
    mode,
    setMode,
    presets,
    addPreset,
    removePreset,
    status,
    totalMs,
    remainingMs,
    activePresetId,
    label,
    endAtMs,
    start,
    pause,
    togglePlayPause,
    stop,
    restart,
    addSeconds,
    setDurationSeconds,
    selectPreset,
    startCustom,
    dismissFinished,
    stopwatchStatus,
    stopwatchElapsedMs,
    stopwatchLaps,
    toggleStopwatch,
    resetStopwatch,
    recordStopwatchLap,
  }
}

export type UseTimersReturn = ReturnType<typeof useTimers>
