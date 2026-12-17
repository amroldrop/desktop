use crate::error::DropLinkError;

#[cfg(windows)]
const FILE_KEY: &str = r"Software\Classes\*\shell\SendWithAmrolDrop";
#[cfg(windows)]
const DIR_KEY: &str = r"Software\Classes\Directory\shell\SendWithAmrolDrop";

/// Registers "Send with AmrolDrop" in the current user's Windows Explorer context menu
/// (HKCU\Software\Classes, no Administrator UAC required).
#[cfg(windows)]
pub fn set_context_menu_enabled(enabled: bool) -> Result<bool, DropLinkError> {
    if enabled {
        register_context_menu()?;
        Ok(true)
    } else {
        unregister_context_menu()?;
        Ok(false)
    }
}

#[cfg(not(windows))]
pub fn set_context_menu_enabled(_enabled: bool) -> Result<bool, DropLinkError> {
    Ok(false)
}

#[cfg(windows)]
pub fn is_context_menu_registered() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegCloseKey, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};

    unsafe {
        let mut hkey = HKEY::default();
        let subkey = HSTRING::from(FILE_KEY);
        if RegOpenKeyExW(HKEY_CURRENT_USER, &subkey, 0, KEY_READ, &mut hkey).is_ok() {
            let _ = RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

#[cfg(not(windows))]
pub fn is_context_menu_registered() -> bool {
    false
}

#[cfg(windows)]
fn register_context_menu() -> Result<(), DropLinkError> {
    let exe_path = std::env::current_exe()
        .map_err(|e| DropLinkError::Internal(format!("Unable to resolve executable path: {e}")))?;
    let exe_str = exe_path.to_string_lossy();
    let command = format!("\"{exe_str}\" --send \"%1\"");
    let icon = format!("\"{exe_str}\",0");

    for base_key in [FILE_KEY, DIR_KEY] {
        write_reg_sz(base_key, None, "Send with AmrolDrop")?;
        write_reg_sz(base_key, Some("Icon"), &icon)?;
        let cmd_key = format!(r"{base_key}\command");
        write_reg_sz(&cmd_key, None, &command)?;
    }
    Ok(())
}

#[cfg(windows)]
fn unregister_context_menu() -> Result<(), DropLinkError> {
    use windows::core::HSTRING;
    use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};

    unsafe {
        for base_key in [FILE_KEY, DIR_KEY] {
            let subkey = HSTRING::from(base_key);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &subkey);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn write_reg_sz(subkey: &str, value_name: Option<&str>, data: &str) -> Result<(), DropLinkError> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    let subkey_h = HSTRING::from(subkey);
    let value_h = value_name.map(HSTRING::from);
    let wide: Vec<u16> = data.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_slice = unsafe {
        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * std::mem::size_of::<u16>())
    };

    unsafe {
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &subkey_h,
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| DropLinkError::Internal(format!("RegCreateKeyExW failed for {subkey}: {e}")))?;

        let name_ptr = match &value_h {
            Some(v) => PCWSTR(v.as_ptr()),
            None => PCWSTR::null(),
        };

        let res = RegSetValueExW(hkey, name_ptr, 0, REG_SZ, Some(byte_slice));
        let _ = RegCloseKey(hkey);
        res.ok()
            .map_err(|e| DropLinkError::Internal(format!("RegSetValueExW failed for {subkey}: {e}")))?;
    }

    Ok(())
}

/// Extracts file/folder paths passed via CLI arguments (e.g. `--send <path>` or positional paths).
pub fn parse_send_cli_args<I: IntoIterator<Item = String>>(args: I) -> Vec<String> {
    let mut out = Vec::new();
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--send" {
            if let Some(p) = iter.next() {
                if !p.trim().is_empty() {
                    out.push(p);
                }
            }
        } else if !arg.starts_with('-') && std::path::Path::new(&arg).exists() {
            out.push(arg);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::parse_send_cli_args;

    #[test]
    fn parses_send_flag_paths() {
        let args = vec![
            "droplink.exe".to_string(),
            "--send".to_string(),
            r"C:\Temp\photo.jpg".to_string(),
            "--send".to_string(),
            r"C:\Temp\folder".to_string(),
        ];
        assert_eq!(
            parse_send_cli_args(args),
            vec![r"C:\Temp\photo.jpg".to_string(), r"C:\Temp\folder".to_string()]
        );
    }
}
