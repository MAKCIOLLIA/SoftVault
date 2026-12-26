use crate::scanner::parse_icon_path;
use anyhow::{anyhow, Context, Result};
use image::{imageops::FilterType, DynamicImage, RgbaImage};
use std::path::Path;

const ICON_TARGET_SIZE: u32 = 128;

/// Извлекает или импортирует иконку из указанного файла
/// (`.svg`, `.png`, `.jpg`, `.jpeg`, `.ico`, `.bmp`, `.webp`, `.gif`, `.tif`, `.tiff`, `.exe`, `.dll`)
/// и сохраняет её как PNG (до 128×128) по пути `dest_png`.
pub fn extract_and_save_icon(source_raw: &str, dest_png: &Path) -> Result<()> {
    let (path, index) = parse_icon_path(source_raw);
    if !path.exists() {
        return Err(anyhow!("Файл иконки не найден: {}", path.display()));
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let img = if ext == "svg" {
        render_svg_to_image(&path, ICON_TARGET_SIZE)?
    } else if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "bmp" | "webp" | "ico" | "gif" | "tif" | "tiff"
    ) {
        match image::open(&path) {
            Ok(i) => i,
            Err(_) if ext == "ico" => extract_icon_win32(&path, index)?,
            Err(e) => return Err(e).context("Не удалось открыть изображение иконки"),
        }
    } else {
        extract_icon_win32(&path, index)?
    };

    let resized = if img.width() > ICON_TARGET_SIZE || img.height() > ICON_TARGET_SIZE {
        img.resize(ICON_TARGET_SIZE, ICON_TARGET_SIZE, FilterType::Lanczos3)
    } else {
        img
    };

    if let Some(parent) = dest_png.parent() {
        std::fs::create_dir_all(parent)?;
    }

    resized
        .save_with_format(dest_png, image::ImageFormat::Png)
        .with_context(|| format!("Не удалось сохранить PNG иконку: {}", dest_png.display()))?;

    Ok(())
}

/// Рендерит векторный `.svg` файл в растровое RGBA-изображение размером `target_size × target_size`.
fn render_svg_to_image(path: &Path, target_size: u32) -> Result<DynamicImage> {
    let svg_data = std::fs::read(path)
        .with_context(|| format!("Не удалось прочитать SVG: {}", path.display()))?;
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(&svg_data, &opt)
        .map_err(|e| anyhow!("Некорректный SVG-файл: {}", e))?;

    let svg_size = tree.size();
    let sx = target_size as f32 / svg_size.width().max(1.0);
    let sy = target_size as f32 / svg_size.height().max(1.0);
    let scale = sx.min(sy);
    let out_w = (svg_size.width() * scale).round().max(1.0) as u32;
    let out_h = (svg_size.height() * scale).round().max(1.0) as u32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(out_w, out_h)
        .ok_or_else(|| anyhow!("Не удалось создать буфер рендера SVG"))?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Конвертируем premultiplied RGBA -> straight RGBA
    let mut rgba = Vec::with_capacity((out_w * out_h * 4) as usize);
    for px in pixmap.pixels() {
        let c = px.demultiply();
        rgba.push(c.red());
        rgba.push(c.green());
        rgba.push(c.blue());
        rgba.push(c.alpha());
    }

    let img = RgbaImage::from_raw(out_w, out_h, rgba)
        .ok_or_else(|| anyhow!("Ошибка сборки RGBA-изображения из SVG"))?;
    Ok(DynamicImage::ImageRgba8(img))
}

/// Извлекает HICON из .exe / .dll / .ico через Win32 API и конвертирует в RGBA DynamicImage.
#[cfg(windows)]
fn extract_icon_win32(path: &Path, index: i32) -> Result<DynamicImage> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PrivateExtractIconsW, HICON};

    let wide_path: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let mut hicon = HICON::default();
        let mut icon_id: u32 = 0;

        // Пробуем извлечь крупную иконку (128x128) через PrivateExtractIconsW (требует буфер [u16; 260])
        let count = if wide_path.len() <= 260 {
            let mut fixed_path = [0u16; 260];
            fixed_path[..wide_path.len()].copy_from_slice(&wide_path);
            PrivateExtractIconsW(
                &fixed_path,
                index,
                128,
                128,
                Some(std::slice::from_mut(&mut hicon)),
                Some(&mut icon_id),
                0,
            )
        } else {
            0
        };

        if count == 0 || hicon.is_invalid() {
            let mut large_icon = HICON::default();
            let extracted = ExtractIconExW(
                PCWSTR(wide_path.as_ptr()),
                index,
                Some(&mut large_icon),
                None,
                1,
            );
            if extracted == 0 || large_icon.is_invalid() {
                return Err(anyhow!("В файле не найдена иконка: {}", path.display()));
            }
            hicon = large_icon;
        }

        let res = hicon_to_dynamic_image(hicon);
        let _ = DestroyIcon(hicon);
        res
    }
}

#[cfg(windows)]
unsafe fn hicon_to_dynamic_image(
    hicon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Result<DynamicImage> {
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    let mut icon_info = ICONINFO::default();
    GetIconInfo(hicon, &mut icon_info).context("GetIconInfo failed")?;

    let hbm_color = icon_info.hbmColor;
    let hbm_mask = icon_info.hbmMask;

    let result = (|| -> Result<DynamicImage> {
        let target_bm = if !hbm_color.is_invalid() {
            hbm_color
        } else {
            hbm_mask
        };

        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            target_bm,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut std::ffi::c_void),
        );
        if got == 0 {
            return Err(anyhow!("GetObjectW failed"));
        }

        let width = bmp.bmWidth.max(1) as u32;
        let height = if hbm_color.is_invalid() {
            (bmp.bmHeight.abs() / 2).max(1) as u32
        } else {
            bmp.bmHeight.abs().max(1) as u32
        };

        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            return Err(anyhow!("CreateCompatibleDC failed"));
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; (width * height * 4) as usize];
        let lines = GetDIBits(
            hdc,
            target_bm,
            0,
            height,
            Some(pixels.as_mut_ptr() as *mut std::ffi::c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        let _ = DeleteDC(hdc);

        if lines == 0 {
            return Err(anyhow!("GetDIBits failed"));
        }

        // BGRA -> RGBA
        let mut any_alpha = false;
        for chunk in pixels.chunks_exact_mut(4) {
            chunk.swap(0, 2);
            if chunk[3] != 0 {
                any_alpha = true;
            }
        }
        // Если у старой 24-bit иконки альфа-канал полностью нулевой, ставим 255
        if !any_alpha {
            for chunk in pixels.chunks_exact_mut(4) {
                chunk[3] = 255;
            }
        }

        let rgba = RgbaImage::from_raw(width, height, pixels)
            .ok_or_else(|| anyhow!("Ошибка сборки буфера RGBA"))?;
        Ok(DynamicImage::ImageRgba8(rgba))
    })();

    if !hbm_color.is_invalid() {
        let _ = DeleteObject(hbm_color);
    }
    if !hbm_mask.is_invalid() {
        let _ = DeleteObject(hbm_mask);
    }

    result
}

#[cfg(not(windows))]
fn extract_icon_win32(_path: &Path, _index: i32) -> Result<DynamicImage> {
    Err(anyhow!("Извлечение иконок из .exe поддерживается только в Windows"))
}

/// Загружает PNG иконку с диска и возвращает оба варианта для кэша UI: цветной и приглушённый (grayscale).
pub fn load_icon_pair(path: &Path) -> Option<(iced::widget::image::Handle, iced::widget::image::Handle)> {
    let img = image::open(path).ok()?;
    Some(dynamic_image_to_icon_pair(img))
}

/// Загружает PNG иконку напрямую из памяти (для портативного SFX-режима без записи на диск).
pub fn load_icon_pair_from_bytes(
    bytes: &[u8],
) -> Option<(iced::widget::image::Handle, iced::widget::image::Handle)> {
    let img = image::load_from_memory(bytes).ok()?;
    Some(dynamic_image_to_icon_pair(img))
}

fn dynamic_image_to_icon_pair(
    img: DynamicImage,
) -> (iced::widget::image::Handle, iced::widget::image::Handle) {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let color_handle = iced::widget::image::Handle::from_rgba(w, h, rgba.as_raw().clone());

    let mut gray_pixels = rgba.into_raw();
    for px in gray_pixels.chunks_exact_mut(4) {
        let lum = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) as u8;
        px[0] = lum;
        px[1] = lum;
        px[2] = lum;
    }
    let gray_handle = iced::widget::image::Handle::from_rgba(w, h, gray_pixels);

    (color_handle, gray_handle)
}
