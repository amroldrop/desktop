use crate::error::DropLinkError;

pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 64 * 1024;

/// Reads plain UTF-8 text from the Windows clipboard (`CF_UNICODETEXT`).
/// Bounded to `MAX_CLIPBOARD_TEXT_BYTES` to prevent large clipboard payloads from consuming memory.
#[cfg(windows)]
pub fn read_system_clipboard_text() -> Result<Option<String>, DropLinkError> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() {
            return Ok(None);
        }
        OpenClipboard(None)
            .map_err(|e| DropLinkError::Internal(format!("OpenClipboard failed: {e}")))?;

        struct ClipboardGuard;
        impl Drop for ClipboardGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _guard = ClipboardGuard;

        let handle: HANDLE = match GetClipboardData(CF_UNICODETEXT) {
            Ok(h) => h,
            Err(_) => return Ok(None),
        };
        if handle.0.is_null() {
            return Ok(None);
        }

        let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(handle.0)) as *const u16;
        if ptr.is_null() {
            return Ok(None);
        }

        let mut len = 0usize;
        let max_u16 = MAX_CLIPBOARD_TEXT_BYTES;
        while len < max_u16 && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        let text = String::from_utf16_lossy(slice);
        let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(handle.0));

        if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
            let mut end = MAX_CLIPBOARD_TEXT_BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            Ok(Some(text[..end].to_string()))
        } else {
            Ok(Some(text))
        }
    }
}

#[cfg(not(windows))]
pub fn read_system_clipboard_text() -> Result<Option<String>, DropLinkError> {
    Ok(None)
}

/// Writes plain UTF-8 text to the Windows clipboard (`CF_UNICODETEXT`).
#[cfg(windows)]
pub fn write_system_clipboard_text(text: &str) -> Result<(), DropLinkError> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_UNICODETEXT: u32 = 13;

    if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
        return Err(DropLinkError::PayloadTooLarge(format!(
            "Clipboard text exceeds maximum {} bytes",
            MAX_CLIPBOARD_TEXT_BYTES
        )));
    }

    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * std::mem::size_of::<u16>();

    unsafe {
        OpenClipboard(None)
            .map_err(|e| DropLinkError::Internal(format!("OpenClipboard failed: {e}")))?;

        struct ClipboardGuard;
        impl Drop for ClipboardGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _guard = ClipboardGuard;

        EmptyClipboard()
            .map_err(|e| DropLinkError::Internal(format!("EmptyClipboard failed: {e}")))?;

        let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len)
            .map_err(|e| DropLinkError::Internal(format!("GlobalAlloc failed: {e}")))?;
        let ptr = GlobalLock(hmem) as *mut u16;
        if ptr.is_null() {
            return Err(DropLinkError::Internal("GlobalLock returned null".into()));
        }
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
        let _ = GlobalUnlock(hmem);

        SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0))
            .map_err(|e| DropLinkError::Internal(format!("SetClipboardData failed: {e}")))?;
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn write_system_clipboard_text(text: &str) -> Result<(), DropLinkError> {
    if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
        return Err(DropLinkError::PayloadTooLarge(format!(
            "Clipboard text exceeds maximum {} bytes",
            MAX_CLIPBOARD_TEXT_BYTES
        )));
    }
    Ok(())
}

pub const DEFAULT_MAX_CLIPBOARD_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// Converts a Windows CF_DIB (BITMAPINFOHEADER, 24-bit BGR or 32-bit BGRA) buffer into PNG bytes.
pub fn dib_to_png(dib: &[u8]) -> Result<Vec<u8>, DropLinkError> {
    if dib.len() < 40 {
        return Err(DropLinkError::BadRequest("Invalid DIB clipboard header".into()));
    }
    let header_size = u32::from_le_bytes([dib[0], dib[1], dib[2], dib[3]]) as usize;
    if header_size < 40 || dib.len() < header_size {
        return Err(DropLinkError::BadRequest("Unsupported DIB header size".into()));
    }
    let width_i32 = i32::from_le_bytes([dib[4], dib[5], dib[6], dib[7]]);
    let height_i32 = i32::from_le_bytes([dib[8], dib[9], dib[10], dib[11]]);
    let bpp = u16::from_le_bytes([dib[14], dib[15]]);
    let compression = u32::from_le_bytes([dib[16], dib[17], dib[18], dib[19]]);

    if width_i32 <= 0 || height_i32 == 0 || width_i32 > 16384 || height_i32.unsigned_abs() > 16384 {
        return Err(DropLinkError::BadRequest("Unsupported DIB image dimensions".into()));
    }
    if compression != 0 && !(compression == 3 && bpp == 32) {
        return Err(DropLinkError::BadRequest(format!(
            "Unsupported DIB compression {compression}"
        )));
    }
    if bpp != 24 && bpp != 32 {
        return Err(DropLinkError::BadRequest(format!(
            "Unsupported DIB bit depth {bpp}"
        )));
    }

    let width = width_i32 as usize;
    let height = height_i32.unsigned_abs() as usize;
    let top_down = height_i32 < 0;
    let mask_offset = if compression == 3 && header_size == 40 { 12 } else { 0 };
    let pixel_offset = header_size + mask_offset;
    let bytes_per_pixel = (bpp / 8) as usize;
    let stride = (width * bytes_per_pixel + 3) & !3;
    let needed = pixel_offset
        .checked_add(stride.checked_mul(height).ok_or_else(|| {
            DropLinkError::BadRequest("DIB dimensions overflow".into())
        })?)
        .ok_or_else(|| DropLinkError::BadRequest("DIB size overflow".into()))?;
    if dib.len() < needed {
        return Err(DropLinkError::BadRequest("Truncated DIB pixel buffer".into()));
    }

    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        let src_row = if top_down { y } else { height - 1 - y };
        let row_start = pixel_offset + src_row * stride;
        let dst_row = y * width * 4;
        for x in 0..width {
            let s = row_start + x * bytes_per_pixel;
            let d = dst_row + x * 4;
            rgba[d] = dib[s + 2];
            rgba[d + 1] = dib[s + 1];
            rgba[d + 2] = dib[s];
            rgba[d + 3] = if bytes_per_pixel == 4 {
                let a = dib[s + 3];
                if a == 0 { 255 } else { a }
            } else {
                255
            };
        }
    }

    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| DropLinkError::Internal(format!("PNG header error: {e}")))?;
        writer
            .write_image_data(&rgba)
            .map_err(|e| DropLinkError::Internal(format!("PNG encode error: {e}")))?;
    }
    Ok(out)
}

/// Converts PNG bytes into a Windows 32-bit BGRA CF_DIB (BITMAPINFOHEADER) buffer.
pub fn png_to_dib(png_bytes: &[u8]) -> Result<Vec<u8>, DropLinkError> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| DropLinkError::BadRequest(format!("Invalid PNG image: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| DropLinkError::BadRequest(format!("PNG decode error: {e}")))?;
    let width = info.width as usize;
    let height = info.height as usize;
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err(DropLinkError::BadRequest("Unsupported PNG dimensions".into()));
    }

    let bytes = &buf[..info.buffer_size()];
    let image_size = width * height * 4;
    let mut dib = vec![0u8; 40 + image_size];

    dib[0..4].copy_from_slice(&40u32.to_le_bytes());
    dib[4..8].copy_from_slice(&(width as i32).to_le_bytes());
    dib[8..12].copy_from_slice(&(height as i32).to_le_bytes());
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&32u16.to_le_bytes());
    dib[16..20].copy_from_slice(&0u32.to_le_bytes());
    dib[20..24].copy_from_slice(&(image_size as u32).to_le_bytes());

    for y in 0..height {
        let dst_row = 40 + (height - 1 - y) * width * 4;
        for x in 0..width {
            let d = dst_row + x * 4;
            let (r, g, b, a) = match info.color_type {
                png::ColorType::Rgba => {
                    let s = (y * width + x) * 4;
                    (bytes[s], bytes[s + 1], bytes[s + 2], bytes[s + 3])
                }
                png::ColorType::Rgb => {
                    let s = (y * width + x) * 3;
                    (bytes[s], bytes[s + 1], bytes[s + 2], 255)
                }
                png::ColorType::GrayscaleAlpha => {
                    let s = (y * width + x) * 2;
                    (bytes[s], bytes[s], bytes[s], bytes[s + 1])
                }
                png::ColorType::Grayscale => {
                    let s = y * width + x;
                    (bytes[s], bytes[s], bytes[s], 255)
                }
                _ => return Err(DropLinkError::BadRequest("Unsupported PNG color type".into())),
            };
            dib[d] = b;
            dib[d + 1] = g;
            dib[d + 2] = r;
            dib[d + 3] = a;
        }
    }

    Ok(dib)
}

#[cfg(windows)]
pub fn read_system_clipboard_image(max_bytes: usize) -> Result<Option<Vec<u8>>, DropLinkError> {
    use windows::Win32::Foundation::{HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const CF_DIB: u32 = 8;

    unsafe {
        if IsClipboardFormatAvailable(CF_DIB).is_err() {
            return Ok(None);
        }
        OpenClipboard(None)
            .map_err(|e| DropLinkError::Internal(format!("OpenClipboard failed: {e}")))?;

        struct ClipboardGuard;
        impl Drop for ClipboardGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _guard = ClipboardGuard;

        let handle: HANDLE = match GetClipboardData(CF_DIB) {
            Ok(h) => h,
            Err(_) => return Ok(None),
        };
        if handle.0.is_null() {
            return Ok(None);
        }

        let hglobal = HGLOBAL(handle.0);
        let size = GlobalSize(hglobal);
        if size < 40 || size > max_bytes.saturating_mul(6).max(64 * 1024 * 1024) {
            return Err(DropLinkError::PayloadTooLarge(
                "Clipboard image exceeds safe processing limit".into(),
            ));
        }

        let ptr = GlobalLock(hglobal) as *const u8;
        if ptr.is_null() {
            return Ok(None);
        }
        let dib_bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(hglobal);

        let png = dib_to_png(&dib_bytes)?;
        if png.len() > max_bytes {
            return Err(DropLinkError::PayloadTooLarge(format!(
                "Clipboard image ({} bytes) exceeds maximum {} bytes",
                png.len(),
                max_bytes
            )));
        }
        Ok(Some(png))
    }
}

#[cfg(not(windows))]
pub fn read_system_clipboard_image(_max_bytes: usize) -> Result<Option<Vec<u8>>, DropLinkError> {
    Ok(None)
}

#[cfg(windows)]
pub fn write_system_clipboard_image(png_bytes: &[u8], max_bytes: usize) -> Result<(), DropLinkError> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    const CF_DIB: u32 = 8;

    if png_bytes.len() > max_bytes {
        return Err(DropLinkError::PayloadTooLarge(format!(
            "Clipboard image ({} bytes) exceeds maximum {} bytes",
            png_bytes.len(),
            max_bytes
        )));
    }

    let dib = png_to_dib(png_bytes)?;

    unsafe {
        OpenClipboard(None)
            .map_err(|e| DropLinkError::Internal(format!("OpenClipboard failed: {e}")))?;

        struct ClipboardGuard;
        impl Drop for ClipboardGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _guard = ClipboardGuard;

        EmptyClipboard()
            .map_err(|e| DropLinkError::Internal(format!("EmptyClipboard failed: {e}")))?;

        let hmem = GlobalAlloc(GMEM_MOVEABLE, dib.len())
            .map_err(|e| DropLinkError::Internal(format!("GlobalAlloc failed: {e}")))?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            return Err(DropLinkError::Internal("GlobalLock returned null".into()));
        }
        std::ptr::copy_nonoverlapping(dib.as_ptr(), ptr, dib.len());
        let _ = GlobalUnlock(hmem);

        SetClipboardData(CF_DIB, HANDLE(hmem.0))
            .map_err(|e| DropLinkError::Internal(format!("SetClipboardData(CF_DIB) failed: {e}")))?;
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn write_system_clipboard_image(png_bytes: &[u8], max_bytes: usize) -> Result<(), DropLinkError> {
    if png_bytes.len() > max_bytes {
        return Err(DropLinkError::PayloadTooLarge(format!(
            "Clipboard image exceeds maximum {} bytes",
            max_bytes
        )));
    }
    let _ = png_to_dib(png_bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{dib_to_png, png_to_dib, write_system_clipboard_image};

    #[test]
    fn round_trips_png_and_cf_dib() {
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ])
            .unwrap();
        }
        let dib = png_to_dib(&png_bytes).unwrap();
        assert_eq!(dib.len(), 40 + 2 * 2 * 4);
        let roundtripped = dib_to_png(&dib).unwrap();
        assert_eq!(&roundtripped[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        // Enforces max_bytes cap before touching OS clipboard
        let err = write_system_clipboard_image(&png_bytes, 4).unwrap_err();
        assert!(err.to_string().contains("exceeds maximum"));
    }
}
