import { invoke } from '@tauri-apps/api/core'
import { AnimatePresence, motion } from 'framer-motion'
import {
  ArrowLeft,
  Download,
  ImagePlus,
  LayoutGrid,
  RotateCcw,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import type {
  DockEntry,
  DockSettings,
  IconSizePreset,
  JellyPreset,
  LauncherHotkeyPreset,
} from '../types'

interface Props {
  settings: DockSettings
  entries: DockEntry[]
  customIcons: Record<string, string>
  onSetCustomIcon: (appId: string, dataUrl: string) => void
  onRemoveCustomIcon: (appId: string) => void
  onUpdate: <K extends keyof DockSettings>(key: K, value: DockSettings[K]) => void
  onReset: () => void
  onReimportPinned: () => void
  onClose: () => void
  onCaptureGuard?: (capturing: boolean) => void
}

async function fileToIconDataUrl(file: File): Promise<string | null> {
  try {
    const rawDataUrl = await new Promise<string | null>((resolve) => {
      const reader = new FileReader()
      reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : null)
      reader.onerror = () => resolve(null)
      reader.readAsDataURL(file)
    })
    if (!rawDataUrl) return null
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image()
      el.onload = () => resolve(el)
      el.onerror = () => reject(new Error('invalid image'))
      el.src = rawDataUrl
    })
    const size = 128
    const canvas = document.createElement('canvas')
    canvas.width = size
    canvas.height = size
    const ctx = canvas.getContext('2d')
    if (!ctx) return null
    const scale = Math.min(size / img.width, size / img.height)
    const w = Math.max(1, Math.round(img.width * scale))
    const h = Math.max(1, Math.round(img.height * scale))
    ctx.drawImage(img, Math.round((size - w) / 2), Math.round((size - h) / 2), w, h)
    return canvas.toDataURL('image/png')
  } catch {
    return null
  }
}

type TabId = 'general' | 'glass' | 'dock'

const TABS: { id: TabId; label: string; icon: React.ReactNode }[] = [
  { id: 'general', label: 'General', icon: <SlidersHorizontal className="h-3 w-3" /> },
  { id: 'glass', label: 'Cristal', icon: <Sparkles className="h-3 w-3" /> },
  { id: 'dock', label: 'Dock', icon: <LayoutGrid className="h-3 w-3" /> },
]

const JELLY_OPTIONS: { id: JellyPreset; label: string }[] = [
  { id: 'suave', label: 'Suave' },
  { id: 'gelatina', label: 'Gelatina' },
  { id: 'extremo', label: 'Extremo' },
]

const SIZE_OPTIONS: { id: IconSizePreset; label: string }[] = [
  { id: 'compacto', label: 'Compacto' },
  { id: 'estandar', label: 'Estándar' },
  { id: 'amplio', label: 'Amplio' },
]

const HOTKEY_OPTIONS: { id: LauncherHotkeyPreset; label: string }[] = [
  { id: 'alt_space', label: 'Alt + Esp' },
  { id: 'ctrl_space', label: 'Ctrl + Esp' },
  { id: 'alt_q', label: 'Alt + Q' },
  { id: 'none', label: 'Off' },
]

function formatMouseButtonLabel(btn: number): string {
  switch (btn) {
    case 1:
      return 'Botón central (Rueda)'
    case 2:
      return 'Botón derecho'
    case 3:
      return 'Botón lateral 4 (Atrás)'
    case 4:
      return 'Botón lateral 5 (Adelante)'
    default:
      return `Botón ${btn}`
  }
}

export function SettingsPanel({
  settings,
  entries,
  customIcons,
  onSetCustomIcon,
  onRemoveCustomIcon,
  onUpdate,
  onReset,
  onReimportPinned,
  onClose,
  onCaptureGuard,
}: Props) {
  const [activeTab, setActiveTab] = useState<TabId>('general')
  const [autostart, setAutostart] = useState(false)
  const [editingIcons, setEditingIcons] = useState(false)
  const [capturingKillBtn, setCapturingKillBtn] = useState(false)
  const [targetAppId, setTargetAppId] = useState<string | null>(null)
  const fileInputRef = useRef<HTMLInputElement | null>(null)
  const onCaptureGuardRef = useRef(onCaptureGuard)
  onCaptureGuardRef.current = onCaptureGuard

  useEffect(() => {
    const handleFocusBack = () => {
      window.setTimeout(() => onCaptureGuardRef.current?.(false), 180)
    }
    window.addEventListener('focus', handleFocusBack)
    return () => {
      window.removeEventListener('focus', handleFocusBack)
      onCaptureGuardRef.current?.(false)
    }
  }, [])

  const openIconPicker = (appId: string) => {
    setTargetAppId(appId)
    onCaptureGuard?.(true)
    fileInputRef.current?.click()
  }

  const handleFileChange = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ''
    onCaptureGuard?.(false)
    if (!file || !targetAppId) return
    const dataUrl = await fileToIconDataUrl(file)
    if (dataUrl) {
      onSetCustomIcon(targetAppId, dataUrl)
    }
  }

  useEffect(() => {
    void invoke<boolean>('get_autostart_enabled')
      .then((enabled) => setAutostart(enabled))
      .catch(() => {})
  }, [])

  const toggleAutostart = async (next: boolean) => {
    try {
      const saved = await invoke<boolean>('set_autostart_enabled', { enabled: next })
      setAutostart(saved)
    } catch {
      // Ignore
    }
  }

  return (
    <div
      onClick={(e) => e.stopPropagation()}
      className="relative flex h-[372px] w-[440px] flex-col p-4 text-white"
    >

      {/* Header */}
      <div className="relative z-10 mb-3 flex items-center justify-between">
        <div className="flex items-center gap-2">
          {editingIcons && (
            <button
              type="button"
              onClick={() => setEditingIcons(false)}
              className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full border border-white/12 bg-white/[0.06] text-white/80 transition hover:bg-white/14 hover:text-white"
              aria-label="Volver a ajustes"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
            </button>
          )}
          <div>
            <h2 className="font-display text-sm font-semibold tracking-tight text-white">
              {editingIcons ? 'Cambiar iconos de apps' : 'Ajustes'}
            </h2>
            <p className="text-[11px] text-[#A1A6B3]">
              {editingIcons
                ? 'Selecciona una app abierta o anclada'
                : 'Configuración de Harbor'}
            </p>
          </div>
        </div>

        <div className="flex items-center gap-1.5">
          {!editingIcons && (
            <motion.button
              whileTap={{ scale: 0.9 }}
              onClick={onReset}
              className="flex cursor-pointer items-center gap-1 rounded-lg border border-white/10 bg-white/[0.05] px-2 py-1 text-[11px] text-white/65 transition hover:bg-white/12 hover:text-white"
              title="Restablecer ajustes"
            >
              <RotateCcw className="h-3 w-3" />
              Reset
            </motion.button>
          )}
          <motion.button
            whileTap={{ scale: 0.88 }}
            onClick={onClose}
            className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-full border border-white/12 bg-white/[0.07] text-white/75 transition hover:bg-white/18 hover:text-white"
            aria-label="Cerrar ajustes"
          >
            <X className="h-3.5 w-3.5" />
          </motion.button>
        </div>
      </div>

      <input
        ref={fileInputRef}
        type="file"
        accept="image/png,image/jpeg,image/webp,image/svg+xml,image/x-icon,.ico"
        className="hidden"
        onChange={(e) => void handleFileChange(e)}
      />

      {editingIcons ? (
        <div className="nusa-scroll relative z-10 min-h-0 flex-1 space-y-2 overflow-y-auto pr-1">
          {entries.length === 0 ? (
            <div className="optical-surface rounded-[18px] p-4 text-center text-xs text-white/55">
              No hay aplicaciones abiertas ni ancladas.
            </div>
          ) : (
            entries.map((entry) => {
              const idLower = entry.id.toLowerCase()
              const hasCustom = Boolean(customIcons[idLower])
              return (
                <div
                  key={entry.id}
                  className="optical-surface flex items-center justify-between gap-2.5 rounded-2xl px-3 py-2"
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <div className="flex h-8 w-8 shrink-0 items-center justify-center overflow-hidden rounded-xl border border-white/10 bg-white/[0.06]">
                      {entry.icon ? (
                        <img
                          src={entry.icon}
                          alt=""
                          className="h-6 w-6 object-contain"
                        />
                      ) : (
                        <span className="font-display text-xs font-semibold text-white/75">
                          {entry.name.slice(0, 1).toUpperCase()}
                        </span>
                      )}
                    </div>
                    <div className="min-w-0">
                      <div className="truncate text-xs font-medium text-white/92">
                        {entry.name}
                      </div>
                      <div className="text-[10px] text-white/45">
                        {entry.pinned && entry.windows.length > 0
                          ? 'Anclada · Abierta'
                          : entry.pinned
                            ? 'Anclada'
                            : 'Abierta'}
                      </div>
                    </div>
                  </div>

                  <div className="flex shrink-0 items-center gap-1.5">
                    {hasCustom && (
                      <button
                        type="button"
                        onClick={() => onRemoveCustomIcon(entry.id)}
                        className="flex h-7 w-7 cursor-pointer items-center justify-center rounded-lg border border-white/10 bg-white/[0.05] text-white/60 transition hover:bg-red-500/20 hover:text-red-300"
                        title="Restaurar icono original"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => openIconPicker(entry.id)}
                      className="flex cursor-pointer items-center gap-1 rounded-lg border border-white/12 bg-white/[0.08] px-2.5 py-1 text-[11px] font-medium text-white/90 transition hover:bg-white/16"
                    >
                      <ImagePlus className="h-3 w-3" />
                      Editar
                    </button>
                  </div>
                </div>
              )
            })
          )}
        </div>
      ) : (
        <>
          {/* Category Segmented Rail */}
          <div className="relative z-10 mb-3 grid grid-cols-3 gap-1 rounded-2xl border border-white/10 bg-white/[0.04] p-1">
            {TABS.map((tab) => {
              const isActive = activeTab === tab.id
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => setActiveTab(tab.id)}
                  className={`relative flex cursor-pointer items-center justify-center gap-1.5 rounded-xl py-1.5 text-[11px] font-medium transition-colors ${
                    isActive ? 'text-[#0B0C10]' : 'text-white/60 hover:text-white'
                  }`}
                >
                  {isActive && (
                    <motion.span
                      layoutId="dock-settings-tab-pill"
                      transition={{ type: 'spring', stiffness: 440, damping: 28 }}
                      className="absolute inset-0 rounded-xl bg-white shadow-[0_2px_10px_rgba(255,255,255,0.2)]"
                    />
                  )}
                  <span className="relative z-10 flex items-center gap-1">
                    {tab.icon}
                    <span>{tab.label}</span>
                  </span>
                </button>
              )
            })}
          </div>

          {/* Content */}
          <div className="nusa-scroll relative z-10 min-h-0 flex-1 overflow-y-auto pr-1">
        <AnimatePresence mode="wait" initial={false}>
          <motion.div
            key={activeTab}
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.14 }}
            className="space-y-3"
          >
            {activeTab === 'general' && (
              <>
                <div className="optical-surface space-y-2.5 rounded-[18px] p-3.5">
                  <SectionLabel>Sustitución de barra de tareas</SectionLabel>
                  <ToggleRow
                    label="Ocultar barra nativa de Windows"
                    description="Se restaura automáticamente al cerrar Harbor"
                    checked={settings.hideNativeTaskbar}
                    onChange={(v) => onUpdate('hideNativeTaskbar', v)}
                  />
                  <div className="pt-0.5">
                    <div className="mb-1.5 flex items-center justify-between">
                      <span className="text-xs font-medium text-white/90">
                        Atajo del lanzador
                      </span>
                      <span className="text-[10px] text-white/40">Win sola + atajo</span>
                    </div>
                    <div className="grid grid-cols-4 gap-1 rounded-xl border border-white/10 bg-black/30 p-1">
                      {HOTKEY_OPTIONS.map((opt) => {
                        const active = settings.launcherHotkey === opt.id
                        return (
                          <button
                            key={opt.id}
                            type="button"
                            onClick={() => onUpdate('launcherHotkey', opt.id)}
                            className={`cursor-pointer rounded-lg py-1 text-[10.5px] font-medium transition ${
                              active
                                ? 'bg-white text-[#0B0C10] shadow-sm'
                                : 'text-white/60 hover:bg-white/[0.06] hover:text-white'
                            }`}
                          >
                            {opt.label}
                          </button>
                        )
                      })}
                    </div>
                  </div>
                  <div className="flex items-center justify-between gap-2 rounded-xl border border-white/8 bg-black/25 px-2.5 py-1.5 text-[10.5px] text-white/55">
                    <span className="flex items-center gap-1.5">
                      <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-[#34D399]" />
                      Rescate rápido siempre disponible en el icono de bandeja
                    </span>
                  </div>
                </div>

                <div className="optical-surface space-y-2.5 rounded-[18px] p-3.5">
                  <SectionLabel>Comportamiento inteligente</SectionLabel>
                  <ToggleRow
                    label="Auto-Hide inteligente"
                    description="Se oculta cuando una ventana toca abajo y reaparece al rozar el borde"
                    checked={settings.smartAutoHide}
                    onChange={(v) => onUpdate('smartAutoHide', v)}
                  />
                  <ToggleRow
                    label="Ocultar en pantalla completa"
                    description="Desaparece automáticamente en juegos y vídeos"
                    checked={settings.autoHideFullscreen}
                    onChange={(v) => onUpdate('autoHideFullscreen', v)}
                  />
                  <ToggleRow
                    label="Iniciar con Windows"
                    description="Abre Harbor automáticamente al encender el PC"
                    checked={autostart}
                    onChange={(v) => void toggleAutostart(v)}
                  />
                  <ToggleRow
                    label="Cerrar paneles al hacer clic fuera"
                    checked={settings.closeOnOutsideClick}
                    onChange={(v) => onUpdate('closeOnOutsideClick', v)}
                  />
                </div>
              </>
            )}

            {activeTab === 'glass' && (
              <div className="optical-surface space-y-4 rounded-[18px] p-4">
                <SectionLabel>Cristal óptico y física</SectionLabel>

                <div>
                  <div className="mb-1.5 flex items-center justify-between text-xs">
                    <span className="text-white/90">Opacidad del cristal</span>
                    <span className="font-mono-chip text-[11px] tabular-nums text-white/55">
                      {settings.glassOpacity}%
                    </span>
                  </div>
                  <input
                    type="range"
                    min={45}
                    max={95}
                    step={1}
                    value={settings.glassOpacity}
                    onChange={(e) => onUpdate('glassOpacity', Number(e.target.value))}
                    className="h-1.5 w-full cursor-pointer appearance-none rounded-full bg-white/15 accent-white"
                  />
                </div>

                <div>
                  <div className="mb-2 text-xs text-white/90">Tamaño de iconos</div>
                  <div className="grid grid-cols-3 gap-1.5 rounded-xl border border-white/10 bg-black/30 p-1">
                    {SIZE_OPTIONS.map((opt) => {
                      const active = settings.iconSize === opt.id
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() => onUpdate('iconSize', opt.id)}
                          className={`cursor-pointer rounded-lg py-1.5 text-[11px] font-medium transition ${
                            active
                              ? 'bg-white text-[#0B0C10] shadow-sm'
                              : 'text-white/60 hover:bg-white/[0.06] hover:text-white'
                          }`}
                        >
                          {opt.label}
                        </button>
                      )
                    })}
                  </div>
                </div>

                <div>
                  <div className="mb-2 text-xs text-white/90">Rebote gelatinoso</div>
                  <div className="grid grid-cols-3 gap-1.5 rounded-xl border border-white/10 bg-black/30 p-1">
                    {JELLY_OPTIONS.map((opt) => {
                      const active = settings.jellyPreset === opt.id
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          onClick={() => onUpdate('jellyPreset', opt.id)}
                          className={`cursor-pointer rounded-lg py-1.5 text-[11px] font-medium transition ${
                            active
                              ? 'bg-white text-[#0B0C10] shadow-sm'
                              : 'text-white/60 hover:bg-white/[0.06] hover:text-white'
                          }`}
                        >
                          {opt.label}
                        </button>
                      )
                    })}
                  </div>
                </div>
              </div>
            )}

            {activeTab === 'dock' && (
              <>
                <div className="optical-surface space-y-2.5 rounded-[18px] p-3.5">
                  <SectionLabel>Elementos de la isla</SectionLabel>
                  <ToggleRow
                    label="Etiquetas y vista de ventanas al pasar el cursor"
                    description="Muestra el nombre o las ventanas abiertas encima del icono"
                    checked={settings.showHoverLabels}
                    onChange={(v) => onUpdate('showHoverLabels', v)}
                  />
                  <ToggleRow
                    label="Mezclador de volumen rápido"
                    description="Rueda del ratón para subir/bajar y clic para mezclador"
                    checked={settings.showVolumeControl}
                    onChange={(v) => onUpdate('showVolumeControl', v)}
                  />
                  <ToggleRow
                    label="Botón de No molestar"
                    description="Silencia y oculta las notificaciones de Zenith con un clic"
                    checked={settings.showDndControl}
                    onChange={(v) => onUpdate('showDndControl', v)}
                  />
                  <ToggleRow
                    label="Integración con Enlace Móvil"
                    description="Muestra tu teléfono y acceso rápido a su pantalla en el lanzador"
                    checked={settings.showPhoneLink}
                    onChange={(v) => onUpdate('showPhoneLink', v)}
                  />
                  <ToggleRow
                    label="Finalizar tarea rápido con ratón"
                    description="Cierra los procesos de una app pulsando un botón sobre su icono"
                    checked={settings.quickKillEnabled}
                    onChange={(v) => {
                      onUpdate('quickKillEnabled', v)
                      if (!v) setCapturingKillBtn(false)
                    }}
                  />
                  {settings.quickKillEnabled && (
                    <div className="flex items-center justify-between gap-2 rounded-xl border border-white/10 bg-black/25 px-3 py-2">
                      <div className="min-w-0">
                        <div className="text-[11px] font-medium text-white/85">
                          Botón asignado
                        </div>
                        <div className="font-mono-chip text-[10px] text-white/55">
                          {capturingKillBtn
                            ? 'Pulsa ahora la rueda o un botón lateral (1, 3, 4)'
                            : formatMouseButtonLabel(settings.quickKillButton)}
                        </div>
                      </div>
                      <div className="flex shrink-0 items-center gap-1.5">
                        {settings.quickKillButton !== 1 && !capturingKillBtn && (
                          <button
                            type="button"
                            onClick={() => onUpdate('quickKillButton', 1)}
                            className="cursor-pointer rounded-lg border border-white/10 bg-white/[0.05] px-2 py-1 text-[10px] text-white/70 transition hover:bg-white/12 hover:text-white"
                            title="Restablecer a botón de la rueda"
                          >
                            Rueda
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => setCapturingKillBtn((v) => !v)}
                          onMouseDown={(e) => {
                            if (!capturingKillBtn) return
                            if (e.button === 0 || e.button === 2) return
                            e.preventDefault()
                            e.stopPropagation()
                            onUpdate('quickKillButton', e.button)
                            setCapturingKillBtn(false)
                          }}
                          onAuxClick={(e) => {
                            if (!capturingKillBtn) return
                            if (e.button === 0 || e.button === 2) return
                            e.preventDefault()
                            e.stopPropagation()
                            onUpdate('quickKillButton', e.button)
                            setCapturingKillBtn(false)
                          }}
                          onContextMenu={(e) => {
                            if (!capturingKillBtn) return
                            e.preventDefault()
                            e.stopPropagation()
                          }}
                          className={`cursor-pointer rounded-lg border px-2.5 py-1 text-[11px] font-medium transition ${
                            capturingKillBtn
                              ? 'animate-pulse border-[#34D399]/50 bg-[#34D399]/20 text-[#34D399]'
                              : 'border-white/12 bg-white/[0.08] text-white/90 hover:bg-white/16'
                          }`}
                        >
                          {capturingKillBtn ? 'Esperando...' : 'Cambiar'}
                        </button>
                      </div>
                    </div>
                  )}
                </div>

                <div className="optical-surface space-y-2.5 rounded-[18px] p-3.5">
                  <SectionLabel>Apps ancladas y apariencia</SectionLabel>
                  <p className="text-[11px] text-white/55">
                    Haz clic derecho en cualquier icono del dock para anclarlo, moverlo o quitarlo.
                  </p>
                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      onClick={() => setEditingIcons(true)}
                      className="flex cursor-pointer items-center gap-1.5 rounded-xl border border-white/14 bg-white/[0.08] px-3 py-1.5 text-[11px] font-medium text-white/92 transition hover:bg-white/16"
                    >
                      <ImagePlus className="h-3.5 w-3.5" />
                      Cambiar iconos de apps
                    </button>
                    <button
                      type="button"
                      onClick={onReimportPinned}
                      className="flex cursor-pointer items-center gap-1.5 rounded-xl border border-white/12 bg-white/[0.06] px-3 py-1.5 text-[11px] font-medium text-white/85 transition hover:bg-white/14"
                    >
                      <Download className="h-3.5 w-3.5" />
                      Importar anclados desde Windows
                    </button>
                  </div>
                </div>
              </>
            )}
          </motion.div>
        </AnimatePresence>
      </div>
        </>
      )}
    </div>
  )
}

function SectionLabel({ children }: { children: React.ReactNode }) {
  return (
    <div className="font-mono-chip text-[10px] uppercase tracking-[0.14em] text-white/40">
      {children}
    </div>
  )
}

function ToggleRow({
  label,
  description,
  checked,
  onChange,
}: {
  label: string
  description?: string
  checked: boolean
  onChange: (next: boolean) => void
}) {
  return (
    <div className="flex items-center justify-between gap-3">
      <div className="min-w-0">
        <div className="text-xs font-medium text-white/90">{label}</div>
        {description && <div className="text-[10.5px] text-white/45">{description}</div>}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        onClick={() => onChange(!checked)}
        className={`relative h-5 w-9 shrink-0 cursor-pointer rounded-full border transition ${
          checked
            ? 'border-white/30 bg-white'
            : 'border-white/15 bg-white/10 hover:bg-white/15'
        }`}
      >
        <motion.span
          layout
          transition={{ type: 'spring', stiffness: 520, damping: 30 }}
          className={`absolute top-0.5 h-3.5 w-3.5 rounded-full ${
            checked ? 'right-0.5 bg-[#0B0C10]' : 'left-0.5 bg-white/80'
          }`}
        />
      </button>
    </div>
  )
}
