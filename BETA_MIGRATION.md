# Horizon Native (`100% Rust`, cero WebView2 / cero Tauri)

Rama **`beta`**: migración completa de Horizon (**Zenith + Harbor**) a un **único binario nativo `horizon.exe`** con paridad funcional frente a Horizon v1.1.0:

- **Direct3D 11 + Direct2D 1.1 + DirectWrite + DirectComposition** (`DXGI_ALPHA_MODE_PREMULTIPLIED`, flip-model swap chain, sin GDI bitmap redirection ni Chromium/WebView2).
- **Taffy** (Flexbox nativo en Rust).
- **Motor propio de físicas *spring*** (`suave`, `gelatina`, `extremo`, `snappy`, `apple_quiet`, `apple_exit`, `dock_mag`) con sub-pasos fijos.
- **WIC + Iconos nativos BGRA directos a VRAM** (`IShellItemImageFactory` / `HICON` / `IWICImagingFactory` → `ID2D1Bitmap1`, **cero PNG / cero base64**).
- **SQLite nativo sin dependencias C** (`winsqlite3.dll` incluido en Windows 11 vía FFI dinámico RAII).
- **Per-Monitor DPI v2**, *click-through* dinámico (`WS_EX_TRANSPARENT`) y *dirty rendering*.

## Workspace

| Crate | Módulos principales |
| --- | --- |
| `crates/horizon-core` | `accent`, `audio` (WASAPI + `IPolicyConfig` salida/entrada), `autostart`, `bluetooth` (SetupAPI + XInput), `calendar` (`.ics`), `call` (ConsentStore + WASAPI capture), `discord_rpc` (pipe + OAuth2 + DPAPI), `hotkey` (`Win` / `Alt+Espacio` / `F23`), `icons` (`BgraBitmap` + caché GPU), `launcher` (fuzzy + frecency + calculadora segura + portapapeles), `media` (SMTC + WIC album art + LRCLIB), `notifications` (`wpndatabase.db` + DND + llamadas entrantes), `phone_link` (`StartMenuCompanion.json` + `phone_apps.db`), `secrets` (DPAPI), `shelf` (`zenith-shelf.json` + `IFileOpenDialog`), `sqlite_win` (`winsqlite3.dll`), `storage`, `system_stats` (CPU/RAM + Open-Meteo), `taskbar`, `timers` (cuenta atrás + cronómetro + vueltas), `watchdog`, `wic` (decodificador + color dominante), `windows_mgr`. |
| `crates/horizon-ui` | `color`, `spring`, `geom`, `layout` (Taffy), `icons_vec` (iconos geométricos Direct2D 1.5px), `d2d` (grain brush GPU, texto wrapped, bitmaps redondeados), `window` (`WM_DROPFILES`, `WM_MBUTTONUP`, `WM_RBUTTONUP`, DPI v2), `tray`. |
| `crates/horizon-native` | Binario único **`horizon.exe`** (`state`, `zenith_view`, `zenith_tabs`, `harbor_view`, `harbor_panels`, `main`). |

> Los proyectos Tauri legacy (`harbor/` y `zenith/`) permanecen intactos en esta rama únicamente como referencia histórica.

## Paridad Completa Migrada (100% Rust Nativo, 0 WebView)

- [x] **Zenith Dynamic Island superior**: reloj en vivo (12h/24h, segundos), barras CPU/RAM, batería PC, clima Open-Meteo y periféricos **Bluetooth / Gamepad** con batería.
- [x] **Carátula de álbum nativa (WIC → `BgraBitmap`)**, tintado óptico del cristal según color dominante, **scrubber interactivo** (`media_seek`) y **letras sincronizadas LRCLIB** (en pestaña y en píldora compacta).
- [x] **Agenda / Calendarios `.ics`** con sincronización automática y alta directa desde Ajustes.
- [x] **Temporizadores y Cronómetro** con rodillos H/M/S, rueda del ratón, presets (5m/15m/25m/45m), barra en píldora compacta, vueltas (`Lap`) y sonido nativo (`MessageBeep`).
- [x] **Historial de notificaciones de Windows (`wpndatabase.db`)** + **banners en vivo** en la píldora, filtros/DND persistido y avatares nativos vía WIC.
- [x] **Llamadas entrantes / activas y Discord Voice RPC** (credenciales cifradas con **DPAPI**, avatares en GPU, controles rápidos Mic Mute / Deafen / Enfocar).
- [x] **Shelf drag-and-drop (`WM_DROPFILES`)** + selector nativo `IFileOpenDialog`, miniaturas GPU, snippets de texto, copiar ruta, revelar en Explorador y abrir.
- [x] **Chat nativo Antigravity (`agy`)** en streaming con persistencia compartida (`agy-chat.json`), modos *Rápido* / *Profundo*, `Ctrl+V` y botones de ejecución para etiquetas `[[HORIZON_ACTION:...]]`.
- [x] **Harbor Dock flotante magnético**: iconos nativos en GPU, *custom pins* persistentes, menú contextual clic derecho (Enfocar, Minimizar, Cerrar, Forzar cierre, Admin, Abrir ubicación, Anclar/Desanclar), Quick-Kill clic central (desactivado por defecto), toggle rápido DND, tamaños `compacto`/`estandar`/`amplio` y ocultado seguro de barra nativa con watchdog.
- [x] **Power Launcher nativo**: apertura instantánea por `Win` / `Alt+Espacio` / `Ctrl+Espacio` / `Alt+Q` / `F23`, fuzzy + frecency, calculadora segura, URLs, chat inline `?pregunta` con `agy`, botón Escudo (Admin), `Ctrl+Shift+Enter`, `Ctrl+O` y `Ctrl+V`.
- [x] **Mezclador de audio WASAPI nativo**: volumen maestro, silencio, sesiones por app y selector de dispositivos de **Salida** y **Entrada (Micrófono)** (`IPolicyConfig`).
- [x] **Phone Link (Enlace Móvil) nativo**: estado, batería, accesos 1-clic (`ms-phone:`) y rejilla de apps Android con iconos nativos.
- [x] **Panel unificado de Ajustes nativo** (4 pestañas: *General*, *Cristal*, *Apps*, *Voz*) accesible desde Harbor, Zenith y bandeja del sistema, incluyendo inicio automático con Windows (`HKCU\...\Run`).

## Pre-releases Beta Publicadas

- `v0.1.0-beta.4` — WIC album art, letras sincronizadas LRCLIB, temporizadores, calendario `.ics`, Bluetooth y rediseño multi-tab de Zenith.
- `v0.1.0-beta.5` — `winsqlite3.dll`, notificaciones reales `wpndatabase.db`, banners en vivo, llamadas, Discord Voice RPC y Shelf drag-and-drop.
- `v0.1.0-beta.6` — Chat Antigravity (`agy`), Phone Link, menú contextual Harbor, entrada de audio, inicio con Windows y Ajustes unificados.
- `v0.1.0-beta.7` — Auditoría final, limpieza de warnings/dependencias, tests ampliados y documentación completa.

## Descargar o compilar `horizon.exe`

- **GitHub Pre-releases:** sección *Releases* (artefactos `horizon.exe` + `horizon-win64.sha256` generados automáticamente por GitHub Actions en `windows-latest`).
- **Compilación local en Windows 11:**
  ```powershell
  cargo build --release -p horizon-native
  # Salida: target\release\horizon.exe
  ```
