import { invoke } from '@tauri-apps/api/core'
import { animate, motion } from 'framer-motion'
import { Disc3, Minus, Music2, Pause, Play, Plus, RefreshCw, SkipBack, SkipForward } from 'lucide-react'
import { useEffect, useRef } from 'react'
import type { LrcLine, LyricsResult } from '../hooks/useLyrics'
import { MediaScrubber } from './MediaScrubber'

export interface MediaState {
  has_session: boolean
  title: string
  artist: string
  album: string
  is_playing: boolean
  position_secs: number
  duration_secs: number
  thumbnail: string | null
}

interface Props {
  media: MediaState
  smoothPos: number
  lyrics: LyricsResult | null
  syncedLines: LrcLine[]
  activeIndex: number
  loadingLyrics: boolean
  offsetSecs: number
  setOffsetSecs: React.Dispatch<React.SetStateAction<number>>
  onReloadLyrics: () => void
  onSeek: (targetSecs: number) => void
  isActiveView: boolean
}

export function MusicLyricsTab({
  media,
  smoothPos,
  lyrics,
  syncedLines,
  activeIndex,
  loadingLyrics,
  offsetSecs,
  setOffsetSecs,
  onReloadLyrics,
  onSeek,
  isActiveView,
}: Props) {
  const lyricsScrollRef = useRef<HTMLDivElement | null>(null)
  const scrollAnimRef = useRef<{ stop: () => void } | null>(null)

  const scrollToActive = (smooth: boolean) => {
    const container = lyricsScrollRef.current
    if (activeIndex < 0 || !container) return
    const activeEl = container.querySelector<HTMLElement>(`[data-line-index="${activeIndex}"]`)
    if (!activeEl) return
    const cRect = container.getBoundingClientRect()
    const eRect = activeEl.getBoundingClientRect()
    if (cRect.height <= 0) return
    const targetTop = Math.max(
      0,
      container.scrollTop + (eRect.top - cRect.top) - cRect.height / 2 + eRect.height / 2,
    )
    scrollAnimRef.current?.stop()
    if (!smooth) {
      container.scrollTop = targetTop
      return
    }
    scrollAnimRef.current = animate(container.scrollTop, targetTop, {
      type: 'spring',
      stiffness: 280,
      damping: 28,
      onUpdate: (v) => {
        container.scrollTop = v
      },
    })
  }

  useEffect(() => {
    if (!isActiveView) return
    const raf = requestAnimationFrame(() => scrollToActive(true))
    return () => cancelAnimationFrame(raf)
  }, [activeIndex, syncedLines.length, isActiveView])

  useEffect(() => {
    if (!isActiveView) return
    const t1 = window.setTimeout(() => scrollToActive(false), 60)
    const t2 = window.setTimeout(() => scrollToActive(true), 260)
    const t3 = window.setTimeout(() => scrollToActive(true), 520)
    return () => {
      window.clearTimeout(t1)
      window.clearTimeout(t2)
      window.clearTimeout(t3)
      scrollAnimRef.current?.stop()
    }
  }, [isActiveView])

  const handleControl = async (action: 'play_pause' | 'next' | 'previous') => {
    try {
      await invoke('media_control', { action })
    } catch {
      // Ignore if session disappeared
    }
  }

  if (!media.has_session) {
    return (
      <div className="optical-surface flex h-full flex-col items-center justify-center gap-3 rounded-[20px] px-6 text-center">
        <div className="flex h-12 w-12 items-center justify-center rounded-2xl border border-white/12 bg-white/[0.05]">
          <Music2 className="h-5 w-5 text-white/55" />
        </div>
        <div>
          <p className="font-display text-sm font-medium text-white">Sin reproducción activa</p>
          <p className="mt-1 max-w-[260px] text-xs leading-relaxed text-[#A1A6B3]">
            Reproduce música en Spotify o en tu navegador para ver los controles y la letra sincronizada.
          </p>
        </div>
      </div>
    )
  }

  return (
    <div className="flex h-full flex-col gap-3">
      {/* Album-tinted Optical Player */}
      <div className="optical-surface relative flex items-center gap-3.5 overflow-hidden rounded-[20px] p-3">
        {media.thumbnail && (
          <img
            src={media.thumbnail}
            alt=""
            className="pointer-events-none absolute inset-0 h-full w-full scale-150 object-cover opacity-28 blur-3xl saturate-150"
          />
        )}

        <motion.div
          animate={{ scale: media.is_playing ? 1 : 0.92 }}
          transition={{ type: 'spring', stiffness: 320, damping: 16 }}
          className="relative z-10 flex h-14 w-14 shrink-0 items-center justify-center overflow-hidden rounded-[14px] border border-white/20 bg-black/40 shadow-[0_8px_20px_rgba(0,0,0,0.45)]"
        >
          {media.thumbnail ? (
            <img src={media.thumbnail} alt={media.title} className="h-full w-full object-cover" />
          ) : (
            <Disc3 className={`h-6 w-6 text-white/60 ${media.is_playing ? 'animate-spin' : ''}`} />
          )}
        </motion.div>

        <div className="relative z-10 min-w-0 flex-1">
          <div className="font-display truncate text-[15px] font-semibold tracking-tight text-white">
            {media.title || 'Sin título'}
          </div>
          <div className="truncate text-xs text-[#A1A6B3]">
            {media.artist || 'Artista desconocido'}
          </div>

          <div className="mt-1.5">
            <MediaScrubber
              positionSecs={smoothPos}
              durationSecs={media.duration_secs}
              onSeek={onSeek}
              compact
            />
          </div>
        </div>

        {/* Translucent Optical Controls */}
        <div className="relative z-10 flex items-center gap-1">
          <motion.button
            whileTap={{ scale: 0.78 }}
            transition={{ type: 'spring', stiffness: 480, damping: 14 }}
            onClick={() => void handleControl('previous')}
            className="cursor-pointer rounded-full p-1.5 text-white/70 transition hover:bg-white/12 hover:text-white"
            title="Anterior"
          >
            <SkipBack className="h-4 w-4" />
          </motion.button>
          <motion.button
            whileHover={{ scale: 1.08 }}
            whileTap={{ scale: 0.84 }}
            transition={{ type: 'spring', stiffness: 480, damping: 14 }}
            onClick={() => void handleControl('play_pause')}
            className="flex h-9 w-9 cursor-pointer items-center justify-center rounded-full bg-white text-[#0B0C10] shadow-[0_4px_16px_rgba(255,255,255,0.28)] transition hover:bg-white/90"
            title={media.is_playing ? 'Pausar' : 'Reproducir'}
          >
            {media.is_playing ? (
              <Pause className="h-4 w-4 fill-current" />
            ) : (
              <Play className="ml-0.5 h-4 w-4 fill-current" />
            )}
          </motion.button>
          <motion.button
            whileTap={{ scale: 0.78 }}
            transition={{ type: 'spring', stiffness: 480, damping: 14 }}
            onClick={() => void handleControl('next')}
            className="cursor-pointer rounded-full p-1.5 text-white/70 transition hover:bg-white/12 hover:text-white"
            title="Siguiente"
          >
            <SkipForward className="h-4 w-4" />
          </motion.button>
        </div>
      </div>

      {/* Depth-of-field Synced Lyrics Stage */}
      <div className="optical-surface relative flex min-h-0 flex-1 flex-col rounded-[20px] px-4 py-3">
        <div className="mb-1 flex items-center justify-between">
          <span className="font-mono-chip text-[10px] uppercase tracking-[0.14em] text-white/45">
            {syncedLines.length > 0 ? 'Letra sincronizada' : 'Letra'}
          </span>

          <div className="flex items-center gap-1.5">
            {syncedLines.length > 0 && (
              <div className="flex items-center gap-0.5 rounded-lg border border-white/10 bg-white/[0.04] px-1.5 py-0.5 text-[10px] text-white/70">
                <button
                  onClick={() => setOffsetSecs((v) => Math.round((v - 0.5) * 10) / 10)}
                  className="cursor-pointer rounded p-0.5 transition hover:bg-white/12 hover:text-white"
                  title="Atrasar letra 0.5s"
                >
                  <Minus className="h-2.5 w-2.5" />
                </button>
                <button
                  onClick={() => setOffsetSecs(0)}
                  className="font-mono-chip cursor-pointer px-1 tabular-nums hover:text-white"
                  title="Restablecer sincronización"
                >
                  {offsetSecs === 0
                    ? '0.0s'
                    : `${offsetSecs > 0 ? '+' : ''}${offsetSecs.toFixed(1)}s`}
                </button>
                <button
                  onClick={() => setOffsetSecs((v) => Math.round((v + 0.5) * 10) / 10)}
                  className="cursor-pointer rounded p-0.5 transition hover:bg-white/12 hover:text-white"
                  title="Adelantar letra 0.5s"
                >
                  <Plus className="h-2.5 w-2.5" />
                </button>
              </div>
            )}

            <motion.button
              whileTap={{ rotate: 180 }}
              onClick={onReloadLyrics}
              className="cursor-pointer rounded-lg p-1 text-white/45 transition hover:bg-white/10 hover:text-white"
              title="Recargar letra"
            >
              <RefreshCw className={`h-3 w-3 ${loadingLyrics ? 'animate-spin' : ''}`} />
            </motion.button>
          </div>
        </div>

        <div
          ref={lyricsScrollRef}
          className="nusa-scroll lyrics-fade-mask relative flex-1 overflow-y-auto overflow-x-hidden pr-1"
        >
          {loadingLyrics ? (
            <div className="flex h-full items-center justify-center text-xs text-white/45">
              Buscando letra...
            </div>
          ) : syncedLines.length > 0 ? (
            <div className="space-y-3.5 py-28 text-center">
              {syncedLines.map((line, i) => {
                const distance = activeIndex >= 0 ? Math.abs(i - activeIndex) : 2
                const isActive = i === activeIndex
                const isPast = i < activeIndex
                return (
                  <div
                    key={`${line.time}-${i}`}
                    data-line-index={i}
                    onClick={() => onSeek(line.time)}
                    style={{
                      transform: isActive ? 'scale(1.03)' : 'scale(1)',
                      opacity: isActive ? 1 : distance === 1 ? 0.58 : isPast ? 0.24 : 0.36,
                    }}
                    className={`cursor-pointer rounded-xl px-3 py-0.5 text-pretty leading-snug transition-[transform,opacity,color,background-color] duration-300 ease-out hover:bg-white/[0.04] hover:opacity-100 ${
                      isActive
                        ? 'font-display text-[15.5px] font-semibold tracking-tight text-white'
                        : 'text-[12.5px] font-medium text-white/80'
                    }`}
                  >
                    {line.text}
                  </div>
                )
              })}
            </div>
          ) : lyrics?.plain_lyrics ? (
            <pre className="whitespace-pre-wrap py-4 text-center font-sans text-xs leading-relaxed text-white/75">
              {lyrics.plain_lyrics}
            </pre>
          ) : (
            <div className="flex h-full items-center justify-center text-xs text-white/40">
              No se encontró letra para esta canción.
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
