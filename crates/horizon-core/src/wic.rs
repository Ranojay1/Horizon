use crate::icons::BgraBitmap;
use std::sync::Arc;

/// Decodes raw encoded image bytes (PNG, JPEG, WebP, GIF, BMP, ICO) into a
/// premultiplied 32-bit BGRA bitmap ready for Direct2D GPU upload.
/// If `max_dim > 0` and the image exceeds `max_dim`, it is scaled proportionally.
pub fn decode_image_to_bgra(bytes: &[u8], max_dim: u32) -> Option<Arc<BgraBitmap>> {
    if bytes.is_empty() || bytes.len() > 16 * 1024 * 1024 {
        return None;
    }
    #[cfg(windows)]
    {
        win_impl::decode_bytes(bytes, max_dim)
    }
    #[cfg(not(windows))]
    {
        let _ = max_dim;
        None
    }
}

/// Decodes an image file from disk into a premultiplied 32-bit BGRA bitmap.
pub fn decode_file_to_bgra(path: &str, max_dim: u32) -> Option<Arc<BgraBitmap>> {
    let bytes = std::fs::read(path).ok()?;
    decode_image_to_bgra(&bytes, max_dim)
}

/// Samples pixels from a premultiplied BGRA bitmap and computes a balanced,
/// non-muddy dominant accent color in normalized `[r, g, b]` (`0.0..=1.0`).
pub fn dominant_color_rgb(bmp: &BgraBitmap) -> [f32; 3] {
    if bmp.width == 0 || bmp.height == 0 || bmp.pixels.len() < 4 {
        return [0.45, 0.52, 0.68];
    }

    let total_px = (bmp.width as usize) * (bmp.height as usize);
    let step = (total_px / 256).max(1);

    let mut sum_r = 0.0f64;
    let mut sum_g = 0.0f64;
    let mut sum_b = 0.0f64;
    let mut weight_sum = 0.0f64;

    let mut fallback_r = 0.0f64;
    let mut fallback_g = 0.0f64;
    let mut fallback_b = 0.0f64;
    let mut fallback_n = 0.0f64;

    let mut idx = 0usize;
    while idx < total_px {
        let base = idx * 4;
        if base + 3 >= bmp.pixels.len() {
            break;
        }
        let a = bmp.pixels[base + 3] as f64 / 255.0;
        if a > 0.25 {
            // Un-premultiply to recover true hue
            let b = (bmp.pixels[base] as f64 / 255.0 / a).clamp(0.0, 1.0);
            let g = (bmp.pixels[base + 1] as f64 / 255.0 / a).clamp(0.0, 1.0);
            let r = (bmp.pixels[base + 2] as f64 / 255.0 / a).clamp(0.0, 1.0);

            fallback_r += r;
            fallback_g += g;
            fallback_b += b;
            fallback_n += 1.0;

            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 0.01 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;

            // Skip near-black, near-white, and desaturated grays for accent vibrancy
            if lum > 0.14 && lum < 0.88 && sat > 0.18 {
                let w = sat * (1.0 - (lum - 0.5).abs());
                sum_r += r * w;
                sum_g += g * w;
                sum_b += b * w;
                weight_sum += w;
            }
        }
        idx += step;
    }

    if weight_sum > 0.01 {
        let r = (sum_r / weight_sum) as f32;
        let g = (sum_g / weight_sum) as f32;
        let b = (sum_b / weight_sum) as f32;
        return [r.clamp(0.08, 0.96), g.clamp(0.08, 0.96), b.clamp(0.08, 0.96)];
    }
    if fallback_n > 0.0 {
        let r = (fallback_r / fallback_n) as f32;
        let g = (fallback_g / fallback_n) as f32;
        let b = (fallback_b / fallback_n) as f32;
        return [r.clamp(0.15, 0.85), g.clamp(0.15, 0.85), b.clamp(0.15, 0.85)];
    }
    [0.45, 0.52, 0.68]
}

#[cfg(windows)]
mod win_impl {
    use crate::icons::BgraBitmap;
    use std::sync::Arc;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::core::Interface;

    pub fn decode_bytes(bytes: &[u8], max_dim: u32) -> Option<Arc<BgraBitmap>> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = factory.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;

            let decoder = factory
                .CreateDecoderFromStream(
                    &stream,
                    std::ptr::null(),
                    WICDecodeMetadataCacheOnDemand,
                )
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;

            let mut src_w = 0u32;
            let mut src_h = 0u32;
            frame.GetSize(&mut src_w, &mut src_h).ok()?;
            if src_w == 0 || src_h == 0 {
                return None;
            }

            let source: IWICBitmapSource = if max_dim > 0 && (src_w > max_dim || src_h > max_dim) {
                let scale = max_dim as f32 / src_w.max(src_h) as f32;
                let dst_w = ((src_w as f32 * scale).round() as u32).max(1);
                let dst_h = ((src_h as f32 * scale).round() as u32).max(1);
                if let Ok(scaler) = factory.CreateBitmapScaler()
                    && scaler
                        .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
                        .is_ok()
                {
                    scaler.cast().ok()?
                } else {
                    frame.cast().ok()?
                }
            } else {
                frame.cast().ok()?
            };

            let converter = factory.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &source,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeCustom,
                )
                .ok()?;

            let mut out_w = 0u32;
            let mut out_h = 0u32;
            converter.GetSize(&mut out_w, &mut out_h).ok()?;
            if out_w == 0 || out_h == 0 {
                return None;
            }

            let stride = out_w.checked_mul(4)?;
            let buf_len = (stride as usize).checked_mul(out_h as usize)?;
            let mut pixels = vec![0u8; buf_len];
            converter
                .CopyPixels(std::ptr::null(), stride, &mut pixels)
                .ok()?;

            Some(Arc::new(BgraBitmap {
                width: out_w,
                height: out_h,
                pixels,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dominant_color_prefers_saturated_pixels() {
        // 2x2: two dark gray pixels, two vibrant blue-violet pixels (BGRA)
        let bmp = BgraBitmap {
            width: 2,
            height: 2,
            pixels: vec![
                20, 20, 20, 255, // dark gray
                220, 80, 60, 255, // blue-dominant (B=220, G=80, R=60)
                220, 80, 60, 255, // blue-dominant
                200, 200, 200, 255, // bright gray
            ],
        };
        let rgb = dominant_color_rgb(&bmp);
        assert!(rgb[2] > rgb[0] && rgb[2] > rgb[1], "got {:?}", rgb);
    }

    #[test]
    fn dominant_color_handles_empty_bitmap() {
        let bmp = BgraBitmap {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
        let rgb = dominant_color_rgb(&bmp);
        assert_eq!(rgb.len(), 3);
    }
}
