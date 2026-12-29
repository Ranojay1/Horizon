use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Clone)]
pub struct BgraBitmap {
    pub width: u32,
    pub height: u32,
    /// Premultiplied 32-bit BGRA pixel buffer suitable for `ID2D1DeviceContext::CreateBitmap`.
    pub pixels: Vec<u8>,
}

const MAX_ICON_CACHE_ENTRIES: usize = 256;

static ICON_CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<BgraBitmap>>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Option<Arc<BgraBitmap>>>> {
    ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(any(windows, test))]
fn premultiply_bgra(pixels: &mut [u8]) {
    let has_alpha = pixels.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !has_alpha {
        for px in pixels.as_chunks_mut::<4>().0 {
            if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                px[3] = 255;
            }
        }
    }
    for px in pixels.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a < 255 {
            px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
            px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
            px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
        }
    }
}

#[cfg(windows)]
mod win_impl {
    use super::{BgraBitmap, premultiply_bgra};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::Arc;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
    };
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Shell::{
        FOLDERID_AppsFolder, IShellItemImageFactory, KF_FLAG_DEFAULT, SHCreateItemFromParsingName,
        SHCreateItemInKnownFolder, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW,
        SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GCLP_HICON, GCLP_HICONSM, GetClassLongPtrW, GetIconInfo, HICON, ICON_BIG,
        ICON_SMALL, ICON_SMALL2, ICONINFO, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_GETICON,
    };
    use windows::core::{PCWSTR, PWSTR};

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    unsafe fn hbitmap_to_bgra(hbm: HBITMAP) -> Option<Arc<BgraBitmap>> {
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

            premultiply_bgra(&mut pixels);
            Some(Arc::new(BgraBitmap {
                width,
                height,
                pixels,
            }))
        }
    }

    unsafe fn hicon_to_bgra(hicon: HICON) -> Option<Arc<BgraBitmap>> {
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

            let result = (|| -> Option<Arc<BgraBitmap>> {
                let target_bm = if !hbm_color.0.is_null() {
                    hbm_color
                } else {
                    hbm_mask
                };
                if target_bm.0.is_null() {
                    return None;
                }

                let mut bm = BITMAP::default();
                if GetObjectW(
                    target_bm,
                    std::mem::size_of::<BITMAP>() as i32,
                    Some(&mut bm as *mut BITMAP as *mut _),
                ) == 0
                    || bm.bmWidth <= 0
                    || bm.bmHeight <= 0
                {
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

                if lines > 0 && !hbm_color.0.is_null() && !hbm_mask.0.is_null() {
                    let has_alpha = pixels.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
                    if !has_alpha {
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
                            for (px, mpx) in pixels
                                .as_chunks_mut::<4>()
                                .0
                                .iter_mut()
                                .zip(mask_pixels.as_chunks::<4>().0.iter())
                            {
                                px[3] = if mpx[0] == 0 { 255 } else { 0 };
                            }
                        }
                    }
                }

                let _ = DeleteDC(mem_dc);
                ReleaseDC(HWND::default(), screen_dc);

                if lines <= 0 {
                    return None;
                }

                premultiply_bgra(&mut pixels);
                Some(Arc::new(BgraBitmap {
                    width,
                    height,
                    pixels,
                }))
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

    fn run_on_sta<F, R>(f: F) -> Option<R>
    where
        F: FnOnce() -> Option<R> + Send + 'static,
        R: Send + 'static,
    {
        use std::sync::{Mutex, OnceLock, mpsc};

        type StaJob = Box<dyn FnOnce() + Send + 'static>;
        static STA_TX: OnceLock<Mutex<mpsc::Sender<StaJob>>> = OnceLock::new();

        let tx = STA_TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<StaJob>();
            let _ = std::thread::Builder::new()
                .name("horizon-icon-sta".into())
                .stack_size(256 * 1024)
                .spawn(move || unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    while let Ok(job) = rx.recv() {
                        job();
                    }
                });
            Mutex::new(tx)
        });

        let (resp_tx, resp_rx) = mpsc::sync_channel(1);
        let job: StaJob = Box::new(move || {
            let _ = resp_tx.send(f());
        });
        tx.lock().ok()?.send(job).ok()?;
        resp_rx.recv().ok().flatten()
    }

    pub fn extract_shell_item_icon(parsing_name: &str) -> Option<Arc<BgraBitmap>> {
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
            let hbm = factory
                .GetImage(sz, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
                .or_else(|_| factory.GetImage(sz, SIIGBF_BIGGERSIZEOK | SIIGBF_RESIZETOFIT))
                .or_else(|_| factory.GetImage(sz, SIIGBF_RESIZETOFIT))
                .ok()?;

            let bmp = hbitmap_to_bgra(hbm);
            let _ = DeleteObject(hbm);
            bmp
        })
    }

    pub fn extract_shgetfileinfo_icon(path: &str) -> Option<Arc<BgraBitmap>> {
        let wide = to_wide(path);
        unsafe {
            let mut shfi = SHFILEINFOW::default();
            let ok = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if ok == 0 || shfi.hIcon.0.is_null() {
                return None;
            }
            let bmp = hicon_to_bgra(shfi.hIcon);
            let _ = DestroyIcon(shfi.hIcon);
            bmp
        }
    }

    pub fn extract_hwnd_icon(hwnd_val: isize) -> Option<Arc<BgraBitmap>> {
        let hwnd = HWND(hwnd_val as *mut core::ffi::c_void);
        unsafe {
            for icon_type in [ICON_BIG, ICON_SMALL2, ICON_SMALL] {
                let mut res: usize = 0;
                let ok = SendMessageTimeoutW(
                    hwnd,
                    WM_GETICON,
                    WPARAM(icon_type as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    120,
                    Some(&mut res),
                );
                if ok.0 != 0 && res != 0 {
                    let hicon = HICON(res as *mut core::ffi::c_void);
                    if let Some(bmp) = hicon_to_bgra(hicon) {
                        return Some(bmp);
                    }
                }
            }

            for idx in [GCLP_HICON, GCLP_HICONSM] {
                let val = GetClassLongPtrW(hwnd, idx);
                if val != 0 {
                    let hicon = HICON(val as *mut core::ffi::c_void);
                    if let Some(bmp) = hicon_to_bgra(hicon) {
                        return Some(bmp);
                    }
                }
            }
        }
        None
    }

    pub fn get_aumid_for_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut len: u32 = 0;
            let _ = GetApplicationUserModelId(handle, &mut len, PWSTR::null());
            if len == 0 {
                let _ = CloseHandle(handle);
                return None;
            }
            let mut buf = vec![0u16; len as usize];
            let res = GetApplicationUserModelId(handle, &mut len, PWSTR(buf.as_mut_ptr()));
            let _ = CloseHandle(handle);
            if res.is_ok() && len > 1 {
                let s = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
                if !s.is_empty() {
                    return Some(s);
                }
            }
            None
        }
    }
}

fn cache_insert_bounded(key: String, val: Option<Arc<BgraBitmap>>) {
    let mut map = cache().lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= MAX_ICON_CACHE_ENTRIES && !map.contains_key(&key) {
        map.clear();
    }
    map.insert(key, val);
}

pub fn get_cached_icon(key: &str) -> Option<Arc<BgraBitmap>> {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .and_then(|v| v.clone())
}

pub fn put_cached_icon(key: &str, bmp: Arc<BgraBitmap>) {
    cache_insert_bounded(key.to_string(), Some(bmp));
}

pub fn remove_cached_icon(key: &str) {
    cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(key);
}

pub fn clear_cache() {
    cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn get_aumid_for_pid(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        win_impl::get_aumid_for_pid(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

pub fn get_icon_for_path(path: &str) -> Option<Arc<BgraBitmap>> {
    get_icon_for_path_with_key(path, None, path)
}

pub fn get_icon_for_path_with_key(
    path: &str,
    fallback_path: Option<&str>,
    cache_key: &str,
) -> Option<Arc<BgraBitmap>> {
    let key = cache_key.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    if let Some(cached) = cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return cached;
    }

    #[cfg(windows)]
    let loaded = win_impl::extract_shell_item_icon(path)
        .or_else(|| win_impl::extract_shgetfileinfo_icon(path))
        .or_else(|| {
            fallback_path.and_then(|fb| {
                win_impl::extract_shell_item_icon(fb)
                    .or_else(|| win_impl::extract_shgetfileinfo_icon(fb))
            })
        });
    #[cfg(not(windows))]
    let loaded: Option<Arc<BgraBitmap>> = {
        let _ = (path, fallback_path);
        None
    };

    cache_insert_bounded(key, loaded.clone());
    loaded
}

/// Fast launcher icon extraction: tries non-STA `SHGetFileInfoW` first for regular file paths
/// so icons appear immediately instead of queueing behind `IShellItemImageFactory` on a single STA thread.
pub fn get_launcher_icon_with_key(
    path: &str,
    fallback_path: Option<&str>,
    cache_key: &str,
) -> Option<Arc<BgraBitmap>> {
    let key = cache_key.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    if let Some(cached) = cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return cached;
    }

    #[cfg(windows)]
    let loaded = {
        let is_shell = path.trim().to_ascii_lowercase().starts_with("shell:");
        if is_shell {
            win_impl::extract_shell_item_icon(path)
                .or_else(|| {
                    fallback_path.and_then(|fb| {
                        win_impl::extract_shgetfileinfo_icon(fb)
                            .or_else(|| win_impl::extract_shell_item_icon(fb))
                    })
                })
        } else {
            win_impl::extract_shgetfileinfo_icon(path)
                .or_else(|| fallback_path.and_then(win_impl::extract_shgetfileinfo_icon))
                .or_else(|| win_impl::extract_shell_item_icon(path))
                .or_else(|| fallback_path.and_then(win_impl::extract_shell_item_icon))
        }
    };
    #[cfg(not(windows))]
    let loaded: Option<Arc<BgraBitmap>> = {
        let _ = (path, fallback_path);
        None
    };

    cache_insert_bounded(key, loaded.clone());
    loaded
}

pub fn get_icon_for_window(
    hwnd: isize,
    pid: u32,
    exe_path: &str,
    cache_key: &str,
) -> Option<Arc<BgraBitmap>> {
    let key = cache_key.trim().to_ascii_lowercase();
    if let Some(cached) = cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return cached;
    }

    #[cfg(windows)]
    let loaded = {
        let aumid_icon = get_aumid_for_pid(pid)
            .and_then(|aumid| win_impl::extract_shell_item_icon(&format!("shell:AppsFolder\\{}", aumid)));
        aumid_icon
            .or_else(|| {
                if !exe_path.is_empty() {
                    win_impl::extract_shell_item_icon(exe_path)
                } else {
                    None
                }
            })
            .or_else(|| win_impl::extract_hwnd_icon(hwnd))
            .or_else(|| {
                if !exe_path.is_empty() {
                    win_impl::extract_shgetfileinfo_icon(exe_path)
                } else {
                    None
                }
            })
    };
    #[cfg(not(windows))]
    let loaded: Option<Arc<BgraBitmap>> = {
        let _ = (hwnd, pid, exe_path);
        None
    };

    cache_insert_bounded(key, loaded.clone());
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiply_scales_rgb_and_fixes_opaque_alpha() {
        let mut px = vec![200, 100, 50, 128];
        premultiply_bgra(&mut px);
        assert_eq!(px[3], 128);
        assert!(px[0] <= 128 && px[1] <= 128 && px[2] <= 128);

        let mut no_alpha = vec![10, 20, 30, 0];
        premultiply_bgra(&mut no_alpha);
        assert_eq!(no_alpha, vec![10, 20, 30, 255]);
    }
}
