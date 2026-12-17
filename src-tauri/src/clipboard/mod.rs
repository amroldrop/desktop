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
pub fn write_system_clipboard_text(_text: &str) -> Result<(), DropLinkError> {
    Ok(())
}
