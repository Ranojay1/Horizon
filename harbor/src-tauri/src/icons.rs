use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(windows)]
mod win_impl {
    use base64::Engine;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use windows::core::{Interface, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC,
        BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    };
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Shell::{
        ExtractIconExW, FOLDERID_AppsFolder, IShellItemImageFactory, KF_FLAG_DEFAULT,
        SHCreateItemFromIDList, SHCreateItemFromParsingName, SHCreateItemInKnownFolder,
        SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SIIGBF_BIGGERSIZEOK,
        SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetClassLongPtrW, GetIconInfo, SendMessageTimeoutW, GCLP_HICON, GCLP_HICONSM,
        HICON, ICONINFO, ICON_BIG, ICON_SMALL, ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Converts a 32-bit HBITMAP (e.g. from IShellItemImageFactory) to `data:image/png;base64,...`.
    unsafe fn hbitmap_to_png_data_url(hbm: HBITMAP) -> Option<String> {
        if hbm.0.is_null() {
            return None;
        }
        unsafe {
            let mut bm = BITMAP::default();
            if GetObjectW(
                hbm,
                std::mem::size_of::<BITMAP>() as i32,
                Some(&mut bm as *mut BITMAP as *mut _),
            ) == 0
                || bm.bmWidth <= 0
                || bm.bmHeight <= 0
            {
                return None;
            }

            let width = bm.bmWidth as u32;
            let height = bm.bmHeight as u32;

            let screen_dc = GetDC(HWND::default());
            if screen_dc.0.is_null() {
                return None;
            }
            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.0.is_null() {
                ReleaseDC(HWND::default(), screen_dc);
                return None;
            }

            let mut bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut pixels = vec![0u8; (width * height * 4) as usize];
            let lines = GetDIBits(
                mem_dc,
                hbm,
                0,
                height,
                Some(pixels.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            );

            let _ = DeleteDC(mem_dc);
            ReleaseDC(HWND::default(), screen_dc);

            if lines <= 0 {
                return None;
            }

            // Ensure non-empty alpha
            let has_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
            if !has_alpha {
                for px in pixels.chunks_exact_mut(4) {
                    if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                        px[3] = 255;
                    }
                }
            }

            // BGRA -> RGBA (un-premultiply if needed? Shell bitmaps are typically straight or clean alpha)
            for px in pixels.chunks_exact_mut(4) {
                px.swap(0, 2);
            }

            let mut png_bytes = Vec::new();
            {
                let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
                encoder.set_color(png::ColorType::Rgba);
                encoder.set_depth(png::BitDepth::Eight);
                encoder.set_compression(png::Compression::Best);
                let mut writer = encoder.write_header().ok()?;
                writer.write_image_data(&pixels).ok()?;
            }

            let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
            Some(format!("data:image/png;base64,{}", b64))
        }
    }

    /// Converts a Win32 HICON into a `data:image/png;base64,...` string.
    pub unsafe fn hicon_to_png_data_url(hicon: HICON) -> Option<String> {
        if hicon.0.is_null() {
            return None;
        }
        unsafe {
            let mut icon_info = ICONINFO::default();
            if GetIconInfo(hicon, &mut icon_info).is_err() {
                return None;
            }

            let hbm_color = icon_info.hbmColor;
            let hbm_mask = icon_info.hbmMask;

            let result = (|| -> Option<String> {
                let target_bm = if !hbm_color.0.is_null() {
                    hbm_color
                } else {
                    hbm_mask
                };
                if target_bm.0.is_null() {
                    return None;
                }

                let mut bm = BITMAP::default();
                let obj_size = GetObjectW(
                    target_bm,
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut BITMAP as *mut _),
                );
                if obj_size == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 {
                    return None;
                }

                let width = bm.bmWidth as u32;
                let height = if hbm_color.0.is_null() {
                    (bm.bmHeight / 2).max(1) as u32
                } else {
                    bm.bmHeight as u32
                };

                let screen_dc = GetDC(HWND::default());
                if screen_dc.0.is_null() {
                    return None;
                }
                let mem_dc = CreateCompatibleDC(screen_dc);
                if mem_dc.0.is_null() {
                    ReleaseDC(HWND::default(), screen_dc);
                    return None;
                }

                let mut bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width as i32,
                        biHeight: -(height as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };

                let mut pixels = vec![0u8; (width * height * 4) as usize];
                let lines = GetDIBits(
                    mem_dc,
                    target_bm,
                    0,
                    height,
                    Some(pixels.as_mut_ptr() as *mut _),
                    &mut bmi,
                    DIB_RGB_COLORS,
                );

                if lines > 0 && !hbm_color.0.is_null() {
                    let has_any_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
                    if !has_any_alpha && !hbm_mask.0.is_null() {
                        let mut mask_pixels = vec![0u8; (width * height * 4) as usize];
                        let mask_lines = GetDIBits(
                            mem_dc,
                            hbm_mask,
                            0,
                            height,
                            Some(mask_pixels.as_mut_ptr() as *mut _),
                            &mut bmi,
                            DIB_RGB_COLORS,
                        );
                        if mask_lines > 0 {
                            for (px, mpx) in
                                pixels.chunks_exact_mut(4).zip(mask_pixels.chunks_exact(4))
                            {
                                px[3] = if mpx[0] == 0 { 255 } else { 0 };
                            }
                        } else {
                            for px in pixels.chunks_exact_mut(4) {
                                px[3] = 255;
                            }
                        }
                    }
                }

                let _ = DeleteDC(mem_dc);
                ReleaseDC(HWND::default(), screen_dc);

                if lines <= 0 {
                    return None;
                }

                for px in pixels.chunks_exact_mut(4) {
                    px.swap(0, 2);
                }

                let mut png_bytes = Vec::new();
                {
                    let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    encoder.set_compression(png::Compression::Best);
                    let mut writer = encoder.write_header().ok()?;
                    writer.write_image_data(&pixels).ok()?;
                }

                let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
                Some(format!("data:image/png;base64,{}", b64))
            })();

            if !hbm_color.0.is_null() {
                let _ = DeleteObject(hbm_color);
            }
            if !hbm_mask.0.is_null() {
                let _ = DeleteObject(hbm_mask);
            }

            result
        }
    }

    /// Runs shell icon extraction on a dedicated STA COM thread so `IShellItemImageFactory`
    /// never fails with `RPC_E_CHANGED_MODE` when called from Tokio's MTA blocking pool.
    fn run_on_sta<F, R>(f: F) -> Option<R>
    where
        F: FnOnce() -> Option<R> + Send + 'static,
        R: Send + 'static,
    {
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            f()
        })
        .join()
        .ok()
        .flatten()
    }

    /// Uses Windows IShellItemImageFactory to extract a crisp 64x64 icon WITHOUT shortcut arrows.
    /// Works for file paths (`.exe`, `.ico`), `shell:AppsFolder\<AUMID>`, and `{GUID}\...` Win32 AppsFolder entries.
    pub fn extract_shell_item_icon(parsing_name: &str) -> Option<String> {
        let name = parsing_name.to_string();
        run_on_sta(move || unsafe {
            let factory: IShellItemImageFactory = if let Some(rel) = name
                .strip_prefix("shell:AppsFolder\\")
                .or_else(|| name.strip_prefix("SHELL:APPSFOLDER\\"))
            {
                let rel_wide = to_wide(rel);
                SHCreateItemInKnownFolder(
                    &FOLDERID_AppsFolder,
                    KF_FLAG_DEFAULT,
                    PCWSTR(rel_wide.as_ptr()),
                )
                .ok()
                .or_else(|| {
                    let full_wide = to_wide(&name);
                    SHCreateItemFromParsingName(PCWSTR(full_wide.as_ptr()), None).ok()
                })?
            } else {
                let wide = to_wide(&name);
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?
            };

            let sz = SIZE { cx: 64, cy: 64 };
            // Try icon-only first (avoids thumbnail boxes on Win32 apps), then fall back to
            // RESIZETOFIT / BIGGERSIZEOK which MSIX/Store apps (Notepad, Bitdefender, etc.) require.
            let hbm = factory
                .GetImage(sz, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
                .or_else(|_| factory.GetImage(sz, SIIGBF_BIGGERSIZEOK | SIIGBF_RESIZETOFIT))
                .or_else(|_| factory.GetImage(sz, SIIGBF_RESIZETOFIT))
                .ok()?;

            let data_url = hbitmap_to_png_data_url(hbm);
            let _ = DeleteObject(hbm);
            data_url
        })
    }

    /// Extracts an icon at a specific index from a `.exe`, `.dll`, or `.ico` (zero shortcut arrows).
    pub fn extract_icon_at_index(path: &str, index: i32) -> Option<String> {
        let wide = to_wide(path);
        unsafe {
            let mut large = HICON::default();
            let count = ExtractIconExW(PCWSTR(wide.as_ptr()), index, Some(&mut large), None, 1);
            if count > 0 && !large.0.is_null() {
                let data_url = hicon_to_png_data_url(large);
                let _ = DestroyIcon(large);
                return data_url;
            }
        }
        None
    }

    /// Reads the AUMID for a packaged MSIX/UWP process (e.g. `5319275A.WhatsAppDesktop_...!App`).
    pub fn get_process_aumid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut len = 0u32;
            let _ = GetApplicationUserModelId(handle, &mut len, PWSTR::null());
            if len == 0 {
                let _ = CloseHandle(handle);
                return None;
            }
            let mut buf = vec![0u16; len as usize];
            let err = GetApplicationUserModelId(handle, &mut len, PWSTR(buf.as_mut_ptr()));
            let _ = CloseHandle(handle);
            if err.0 == 0 && len > 1 {
                let s = String::from_utf16_lossy(&buf[..(len - 1) as usize]);
                if !s.is_empty() {
                    return Some(s);
                }
            }
        }
        None
    }

    /// Fallback for MSIX/UWP apps: reads the PNG logo declared in AppxManifest.xml directly from disk.
    pub fn extract_msix_manifest_logo(exe_path: &str) -> Option<String> {
        let mut dir = Path::new(exe_path).parent()?;
        let mut manifest_dir: Option<PathBuf> = None;
        for _ in 0..4 {
            if dir.join("AppxManifest.xml").exists() {
                manifest_dir = Some(dir.to_path_buf());
                break;
            }
            dir = dir.parent()?;
        }
        let pkg_root = manifest_dir?;
        let xml = std::fs::read_to_string(pkg_root.join("AppxManifest.xml")).ok()?;

        // Look for Square44x44Logo="..." or Logo="..."
        let mut candidates_rel: Vec<String> = Vec::new();
        for attr in ["Square44x44Logo=\"", "Square150x150Logo=\"", "<Logo>"] {
            if let Some(pos) = xml.find(attr) {
                let rest = &xml[pos + attr.len()..];
                let end_char = if attr.starts_with('<') { '<' } else { '"' };
                if let Some(end) = rest.find(end_char) {
                    let rel = rest[..end].trim();
                    if !rel.is_empty() {
                        candidates_rel.push(rel.to_string());
                    }
                }
            }
        }

        for rel in candidates_rel {
            let full = pkg_root.join(&rel);
            if let Some(best_png) = pick_best_msix_png(&full) {
                if let Ok(bytes) = std::fs::read(best_png) {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
                    return Some(format!("data:image/png;base64,{}", b64));
                }
            }
        }
        None
    }

    fn pick_best_msix_png(base: &Path) -> Option<PathBuf> {
        let parent = base.parent()?;
        let stem = base.file_stem()?.to_str()?.to_ascii_lowercase();
        let entries = std::fs::read_dir(parent).ok()?;

        let mut best: Option<(i32, PathBuf)> = None;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension()
                .map(|e| !e.eq_ignore_ascii_case("png"))
                .unwrap_or(true)
            {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = fname.to_ascii_lowercase();
            if !lower.starts_with(&stem) {
                continue;
            }
            // Prefer unplated dark-friendly / high-DPI targets over high-contrast black/white
            let mut score = 10;
            if lower.contains("contrast") {
                score -= 50;
            }
            if lower.contains("altform-unplated") {
                score += 35;
            }
            if lower.contains("targetsize-64") || lower.contains("targetsize-48") {
                score += 30;
            } else if lower.contains("targetsize-96") || lower.contains("targetsize-256") {
                score += 25;
            } else if lower.contains("scale-200") {
                score += 22;
            } else if lower.contains("scale-150") {
                score += 18;
            } else if lower.contains("scale-100") {
                score += 12;
            }

            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                best = Some((score, p));
            }
        }

        if let Some((_, p)) = best {
            return Some(p);
        }
        if base.exists() {
            return Some(base.to_path_buf());
        }
        None
    }

    /// Resolves a `.lnk` file's target path and custom icon location (if any).
    pub fn resolve_lnk_info(lnk_path: &str) -> (Option<String>, Option<(String, i32)>) {
        use windows::Win32::System::Com::{
            CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let wide = to_wide(lnk_path);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let Ok(link): Result<IShellLinkW, _> =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
            else {
                return (None, None);
            };
            let Ok(persist): Result<IPersistFile, _> = link.cast() else {
                return (None, None);
            };
            if persist.Load(PCWSTR(wide.as_ptr()), STGM(0)).is_err() {
                return (None, None);
            }

            let mut target_buf = [0u16; 1024];
            let target = if link
                .GetPath(&mut target_buf, std::ptr::null_mut(), 0)
                .is_ok()
            {
                let len = target_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(target_buf.len());
                if len > 0 {
                    Some(String::from_utf16_lossy(&target_buf[..len]))
                } else {
                    None
                }
            } else {
                None
            };

            let mut icon_buf = [0u16; 1024];
            let mut icon_idx = 0i32;
            let icon_loc = if link.GetIconLocation(&mut icon_buf, &mut icon_idx).is_ok() {
                let len = icon_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(icon_buf.len());
                if len > 0 {
                    let raw = String::from_utf16_lossy(&icon_buf[..len]);
                    let expanded = expand_env_vars(&raw);
                    if !expanded.is_empty() {
                        Some((expanded, icon_idx))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };

            (target, icon_loc)
        }
    }

    fn expand_env_vars(input: &str) -> String {
        let mut out = input.to_string();
        for (k, v) in std::env::vars() {
            let token = format!("%{}%", k);
            if out.to_ascii_lowercase().contains(&token.to_ascii_lowercase()) {
                // Case-insensitive replace
                let lower_out = out.to_ascii_lowercase();
                let lower_tok = token.to_ascii_lowercase();
                if let Some(idx) = lower_out.find(&lower_tok) {
                    out.replace_range(idx..idx + token.len(), &v);
                }
            }
        }
        out
    }

    /// Extracts a clean icon from a `.lnk`'s target PIDL (works for File Explorer & UWP shortcuts without shortcut arrows!).
    fn extract_lnk_pidl_icon(lnk_path: &str) -> Option<String> {
        use windows::Win32::System::Com::{
            CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM,
        };
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        let wide = to_wide(lnk_path);
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            persist.Load(PCWSTR(wide.as_ptr()), STGM(0)).ok()?;

            let pidl = link.GetIDList().ok()?;
            if pidl.is_null() {
                return None;
            }
            let factory_res: Result<IShellItemImageFactory, _> = SHCreateItemFromIDList(pidl);
            CoTaskMemFree(Some(pidl as *const _));

            let factory = factory_res.ok()?;
            let hbm = factory
                .GetImage(
                    SIZE { cx: 64, cy: 64 },
                    SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
                )
                .ok()?;
            let data_url = hbitmap_to_png_data_url(hbm);
            let _ = DeleteObject(hbm);
            data_url
        }
    }

    pub fn extract_file_icon_clean(path: &str) -> Option<String> {
        let lower = path.to_ascii_lowercase();

        // If it's a .lnk shortcut, NEVER call SHGetFileInfoW on the .lnk directly (it paints the white shortcut arrow!)
        if lower.ends_with(".lnk") {
            let (target, icon_loc) = resolve_lnk_info(path);

            // 1. Custom IconLocation from the shortcut itself (e.g. .ico, .dll, .exe + index)
            if let Some((icon_path, icon_idx)) = icon_loc {
                if Path::new(&icon_path).exists() {
                    if let Some(url) = extract_icon_at_index(&icon_path, icon_idx) {
                        return Some(url);
                    }
                    if let Some(url) = extract_shell_item_icon(&icon_path) {
                        return Some(url);
                    }
                }
            }

            // 2. Target executable directly (no shortcut arrow!)
            if let Some(target_exe) = target {
                if !target_exe.is_empty() && Path::new(&target_exe).exists() {
                    if let Some(url) = extract_exe_or_shell_icon(&target_exe) {
                        return Some(url);
                    }
                }
            }

            // 3. Target Shell PIDL (handles File Explorer & Store/UWP shortcuts cleanly with NO shortcut arrow!)
            if let Some(url) = extract_lnk_pidl_icon(path) {
                return Some(url);
            }

            // 4. Last-resort fallback
            return extract_shell_item_icon(path);
        }

        // Steam / Epic .url game shortcuts: read IconFile= & IconIndex= cleanly (no shortcut arrow!)
        if path.to_ascii_lowercase().ends_with(".url") {
            if let Ok(content) = std::fs::read_to_string(path) {
                let mut icon_file: Option<String> = None;
                let mut icon_idx: i32 = 0;
                for line in content.lines() {
                    let trimmed = line.trim();
                    if let Some((k, v)) = trimmed.split_once('=') {
                        if k.eq_ignore_ascii_case("IconFile") {
                            let val = v.trim().trim_matches('"');
                            if !val.is_empty() {
                                icon_file = Some(val.to_string());
                            }
                        } else if k.eq_ignore_ascii_case("IconIndex") {
                            if let Ok(idx) = v.trim().parse::<i32>() {
                                icon_idx = idx;
                            }
                        }
                    }
                }
                if let Some(ref ic) = icon_file {
                    if Path::new(ic).exists() {
                        if icon_idx != 0 {
                            if let Some(url) = extract_icon_at_index(ic, icon_idx) {
                                return Some(url);
                            }
                        }
                        if let Some(url) = extract_exe_or_shell_icon(ic) {
                            return Some(url);
                        }
                    }
                }
            }
            return extract_shell_item_icon(path);
        }

        extract_exe_or_shell_icon(path)
    }

    pub fn extract_exe_or_shell_icon(path: &str) -> Option<String> {
        // Direct shell:AppsFolder\<AUMID> parsing names (UWP / MSIX / Store apps)
        if path.to_ascii_lowercase().starts_with("shell:") {
            return extract_shell_item_icon(path);
        }

        // For MSIX / WindowsApps executables, read manifest logo first (crisp native PNG!)
        if path.to_ascii_lowercase().contains("\\windowsapps\\") {
            if let Some(url) = extract_msix_manifest_logo(path) {
                return Some(url);
            }
        }

        // 1. High-DPI 64x64 icon via IShellItemImageFactory (no shortcut arrow, clean alpha)
        if let Some(url) = extract_shell_item_icon(path) {
            return Some(url);
        }

        // 2. ExtractIconExW directly from the executable
        if let Some(url) = extract_icon_at_index(path, 0) {
            return Some(url);
        }

        // 3. SHGetFileInfoW fallback
        let wide = to_wide(path);
        unsafe {
            let mut shfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if res == 0 || shfi.hIcon.0.is_null() {
                return None;
            }
            let data_url = hicon_to_png_data_url(shfi.hIcon);
            let _ = DestroyIcon(shfi.hIcon);
            data_url
        }
    }

    pub fn extract_window_icon(hwnd_raw: isize) -> Option<String> {
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let mut result: usize = 0;
            for icon_type in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
                let ok = SendMessageTimeoutW(
                    hwnd,
                    WM_GETICON,
                    WPARAM(icon_type as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    80,
                    Some(&mut result),
                );
                if ok.0 != 0 && result != 0 {
                    let hicon = HICON(result as *mut _);
                    if let Some(url) = hicon_to_png_data_url(hicon) {
                        return Some(url);
                    }
                }
            }

            for idx in [GCLP_HICON, GCLP_HICONSM] {
                let raw = GetClassLongPtrW(hwnd, idx);
                if raw != 0 {
                    let hicon = HICON(raw as *mut _);
                    if let Some(url) = hicon_to_png_data_url(hicon) {
                        return Some(url);
                    }
                }
            }
        }
        None
    }
}

pub fn get_aumid_for_pid(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        win_impl::get_process_aumid(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

pub fn get_icon_for_path(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let key = format!("path2:{}", path.to_ascii_lowercase());
    if let Ok(guard) = cache().lock() {
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
    }

    #[cfg(windows)]
    let extracted = win_impl::extract_file_icon_clean(path);
    #[cfg(not(windows))]
    let extracted: Option<String> = None;

    if let Ok(mut guard) = cache().lock() {
        if guard.len() >= 128 {
            guard.clear();
        }
        guard.insert(key, extracted.clone());
    }
    extracted
}

pub fn get_icon_for_window(
    hwnd: isize,
    pid: u32,
    exe_path: &str,
    app_key: &str,
) -> Option<String> {
    let key = if !exe_path.is_empty()
        && !exe_path
            .to_ascii_lowercase()
            .ends_with("applicationframehost.exe")
    {
        format!("winpath2:{}", exe_path.to_ascii_lowercase())
    } else {
        format!("win2:{}", app_key.to_ascii_lowercase())
    };

    if let Ok(guard) = cache().lock() {
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
    }

    #[cfg(windows)]
    let extracted = {
        let mut found: Option<String> = None;

        // 1. Packaged MSIX / UWP app via AUMID (`shell:AppsFolder\<AUMID>`) — best quality for Store apps like WhatsApp!
        if let Some(aumid) = win_impl::get_process_aumid(pid) {
            let apps_folder = format!("shell:AppsFolder\\{}", aumid);
            found = win_impl::extract_shell_item_icon(&apps_folder);
        }

        // 2. MSIX AppxManifest.xml direct PNG asset fallback
        if found.is_none() && exe_path.to_ascii_lowercase().contains("\\windowsapps\\") {
            found = win_impl::extract_msix_manifest_logo(exe_path);
        }

        // 3. Regular Win32 exe high-DPI icon
        if found.is_none()
            && !exe_path.is_empty()
            && !exe_path
                .to_ascii_lowercase()
                .ends_with("applicationframehost.exe")
        {
            found = win_impl::extract_exe_or_shell_icon(exe_path);
        }

        // 4. Live window WM_GETICON fallback
        if found.is_none() {
            found = win_impl::extract_window_icon(hwnd);
        }

        found
    };

    #[cfg(not(windows))]
    let extracted: Option<String> = None;

    if let Ok(mut guard) = cache().lock() {
        if guard.len() >= 128 {
            guard.clear();
        }
        guard.insert(key, extracted.clone());
    }
    extracted
}
