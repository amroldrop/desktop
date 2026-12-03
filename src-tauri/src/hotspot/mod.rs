use crate::error::DropLinkError;
use crate::types::{HotspotOperationalState, HotspotStatus};

fn default_manual_instructions() -> Vec<String> {
    vec![
        "Open Windows Settings -> Network & internet -> Mobile hotspot.".to_string(),
        "Turn on 'Mobile hotspot' (or 'Share my Internet connection with other devices').".to_string(),
        "Connect your Android phone to the hotspot Wi-Fi SSID shown in Windows Settings.".to_string(),
        "Click Refresh in DropLink once the hotspot is active.".to_string(),
    ]
}

/// Inspects Windows Mobile Hotspot availability and current operational state using
/// WinRT `NetworkOperatorTetheringManager` + network adapter inspection.
/// Never uses `netsh hostednetwork` and never falsely reports `Active`.
pub async fn get_hotspot_status() -> HotspotStatus {
    tokio::task::spawn_blocking(inspect_hotspot_blocking)
        .await
        .unwrap_or_else(|e| HotspotStatus {
            state: HotspotOperationalState::Error,
            is_available: false,
            is_enabled: false,
            can_start_programmatically: false,
            ssid: None,
            passphrase: None,
            max_client_count: None,
            client_count: None,
            tethering_operational_state: "Error".to_string(),
            capability_status: "Unknown".to_string(),
            message: format!("Failed to inspect hotspot status: {e}"),
            manual_instructions: default_manual_instructions(),
        })
}

/// Attempts to start Windows Mobile Hotspot programmatically via WinRT `StartTetheringAsync`.
pub async fn start_hotspot() -> Result<HotspotStatus, DropLinkError> {
    tokio::task::spawn_blocking(start_hotspot_blocking)
        .await
        .map_err(|e| DropLinkError::Hotspot(format!("Hotspot task panicked: {e}")))?
}

/// Opens Windows Settings directly to the Mobile Hotspot page (`ms-settings:network-mobilehotspot`).
pub fn open_hotspot_settings() -> Result<(), DropLinkError> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = "ms-settings:network-mobilehotspot\0".encode_utf16().collect();

        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };

        // ShellExecuteW returns > 32 on success.
        if (result.0 as isize) <= 32 {
            return Err(DropLinkError::Hotspot(
                "Could not open Windows Mobile Hotspot settings URI (ms-settings:network-mobilehotspot).".into(),
            ));
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err(DropLinkError::Hotspot(
            "Windows Mobile Hotspot settings are only available on Windows.".into(),
        ))
    }
}

#[cfg(windows)]
fn init_com_mta() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

#[cfg(windows)]
fn find_tethering_profile() -> Option<(
    windows::Networking::Connectivity::ConnectionProfile,
    windows::Networking::NetworkOperators::TetheringCapability,
    windows::Networking::NetworkOperators::NetworkOperatorTetheringManager,
)> {
    use windows::Networking::Connectivity::NetworkInformation;
    use windows::Networking::NetworkOperators::{
        NetworkOperatorTetheringManager, TetheringCapability,
    };

    let mut candidates = Vec::new();
    if let Ok(internet) = NetworkInformation::GetInternetConnectionProfile() {
        candidates.push(internet);
    }
    if let Ok(profiles) = NetworkInformation::GetConnectionProfiles() {
        if let Ok(len) = profiles.Size() {
            for i in 0..len {
                if let Ok(p) = profiles.GetAt(i) {
                    candidates.push(p);
                }
            }
        }
    }

    let mut fallback = None;
    for profile in candidates {
        let cap = NetworkOperatorTetheringManager::GetTetheringCapabilityFromConnectionProfile(&profile)
            .unwrap_or(TetheringCapability::DisabledBySystemCapability);
        if let Ok(mgr) = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile) {
            if cap == TetheringCapability::Enabled {
                return Some((profile, cap, mgr));
            }
            if fallback.is_none() {
                fallback = Some((profile, cap, mgr));
            }
        }
    }
    fallback
}

#[cfg(windows)]
fn capability_label(cap: windows::Networking::NetworkOperators::TetheringCapability) -> String {
    use windows::Networking::NetworkOperators::TetheringCapability;
    match cap {
        TetheringCapability::Enabled => "Enabled",
        TetheringCapability::DisabledByGroupPolicy => "DisabledByGroupPolicy",
        TetheringCapability::DisabledByHardwareLimitation => "DisabledByHardwareLimitation",
        TetheringCapability::DisabledByOperator => "DisabledByOperator",
        TetheringCapability::DisabledBySku => "DisabledBySku",
        TetheringCapability::DisabledByRequiredAppNotInstalled => "DisabledByRequiredAppNotInstalled",
        TetheringCapability::DisabledDueToUnknownCause => "DisabledDueToUnknownCause",
        TetheringCapability::DisabledBySystemCapability => "DisabledBySystemCapability",
        _ => "Unknown",
    }
    .to_string()
}

#[cfg(windows)]
fn status_from_manager(
    cap: windows::Networking::NetworkOperators::TetheringCapability,
    mgr: &windows::Networking::NetworkOperators::NetworkOperatorTetheringManager,
) -> HotspotStatus {
    use windows::Networking::NetworkOperators::{TetheringCapability, TetheringOperationalState};

    let op_state = mgr
        .TetheringOperationalState()
        .unwrap_or(TetheringOperationalState::Unknown);

    let op_label = match op_state {
        TetheringOperationalState::On => "On",
        TetheringOperationalState::Off => "Off",
        TetheringOperationalState::InTransition => "InTransition",
        TetheringOperationalState::Unknown => "Unknown",
        _ => "Unknown",
    }
    .to_string();

    let cap_label = capability_label(cap);
    let is_available = cap == TetheringCapability::Enabled;
    let is_enabled = op_state == TetheringOperationalState::On;

    let (ssid, passphrase) = match mgr.GetCurrentAccessPointConfiguration() {
        Ok(cfg) => (
            cfg.Ssid().ok().map(|s| s.to_string()).filter(|s| !s.is_empty()),
            cfg.Passphrase()
                .ok()
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty()),
        ),
        Err(_) => (None, None),
    };

    let client_count = mgr.ClientCount().ok();
    let max_client_count = mgr.MaxClientCount().ok();

    let state = match op_state {
        TetheringOperationalState::On => HotspotOperationalState::Active,
        TetheringOperationalState::InTransition => HotspotOperationalState::Starting,
        TetheringOperationalState::Off => {
            if is_available {
                HotspotOperationalState::Off
            } else {
                HotspotOperationalState::Unavailable
            }
        }
        _ => {
            if is_available {
                HotspotOperationalState::Off
            } else {
                HotspotOperationalState::Unavailable
            }
        }
    };

    let message = match state {
        HotspotOperationalState::Active => {
            if let Some(ref s) = ssid {
                format!("Windows Mobile Hotspot is active (SSID: {s}).")
            } else {
                "Windows Mobile Hotspot is active.".to_string()
            }
        }
        HotspotOperationalState::Starting => {
            "Windows Mobile Hotspot is transitioning...".to_string()
        }
        HotspotOperationalState::Off => {
            "Windows Mobile Hotspot is ready and currently off. You can start it from DropLink or Windows Settings.".to_string()
        }
        HotspotOperationalState::Unavailable => format!(
            "Programmatic Mobile Hotspot control reports capability '{cap_label}'. If your PC uses an offline hotspot or Wi-Fi adapter without an active internet profile, enable Mobile Hotspot manually in Windows Settings."
        ),
        HotspotOperationalState::Stopping | HotspotOperationalState::Error => {
            "Hotspot is not active.".to_string()
        }
    };

    HotspotStatus {
        state,
        is_available,
        is_enabled,
        can_start_programmatically: is_available,
        ssid,
        passphrase,
        max_client_count,
        client_count,
        tethering_operational_state: op_label,
        capability_status: cap_label,
        message,
        manual_instructions: default_manual_instructions(),
    }
}

#[cfg(windows)]
fn inspect_hotspot_blocking() -> HotspotStatus {
    init_com_mta();

    if let Some((_profile, cap, mgr)) = find_tethering_profile() {
        return status_from_manager(cap, &mgr);
    }

    // No WinRT connection profile was returned (common when completely offline with no active
    // network profile on Windows). Never falsely report Active — report unavailable/manual instructions.
    HotspotStatus {
        state: HotspotOperationalState::Unavailable,
        is_available: false,
        is_enabled: false,
        can_start_programmatically: false,
        ssid: None,
        passphrase: None,
        max_client_count: None,
        client_count: None,
        tethering_operational_state: "Unknown".to_string(),
        capability_status: "NoActiveConnectionProfile".to_string(),
        message: "Windows did not expose an active WinRT tethering profile (often happens when offline before Mobile Hotspot is enabled). Open Windows Mobile Hotspot Settings to turn it on manually, or connect an adapter first.".to_string(),
        manual_instructions: default_manual_instructions(),
    }
}

#[cfg(windows)]
fn start_hotspot_blocking() -> Result<HotspotStatus, DropLinkError> {
    use windows::Networking::NetworkOperators::{TetheringCapability, TetheringOperationStatus};

    init_com_mta();

    let Some((_profile, cap, mgr)) = find_tethering_profile() else {
        return Err(DropLinkError::Hotspot(
            "Windows Mobile Hotspot could not be started programmatically because no active WinRT connection profile was found. Please open Mobile Hotspot Settings and turn it on manually.".into(),
        ));
    };

    if cap != TetheringCapability::Enabled {
        let label = capability_label(cap);
        return Err(DropLinkError::Hotspot(format!(
            "Windows reports tethering capability '{label}'. Please turn on Mobile Hotspot manually in Windows Settings."
        )));
    }

    let op = mgr
        .StartTetheringAsync()
        .map_err(|e| DropLinkError::Hotspot(format!("StartTetheringAsync failed: {e}")))?;

    let result = op
        .get()
        .map_err(|e| DropLinkError::Hotspot(format!("Hotspot startup failed: {e}")))?;

    let op_status = result
        .Status()
        .unwrap_or(TetheringOperationStatus::Unknown);

    if op_status != TetheringOperationStatus::Success {
        let detail = result
            .AdditionalErrorMessage()
            .map(|s| s.to_string())
            .unwrap_or_default();
        return Err(DropLinkError::Hotspot(format!(
            "Windows failed to start Mobile Hotspot ({op_status:?}): {detail}. Try opening Windows Mobile Hotspot Settings manually."
        )));
    }

    Ok(status_from_manager(cap, &mgr))
}

#[cfg(not(windows))]
fn inspect_hotspot_blocking() -> HotspotStatus {
    HotspotStatus {
        state: HotspotOperationalState::Unavailable,
        is_available: false,
        is_enabled: false,
        can_start_programmatically: false,
        ssid: None,
        passphrase: None,
        max_client_count: None,
        client_count: None,
        tethering_operational_state: "Unavailable".to_string(),
        capability_status: "NonWindows".to_string(),
        message: "Windows Mobile Hotspot is only supported on Windows.".to_string(),
        manual_instructions: default_manual_instructions(),
    }
}

#[cfg(not(windows))]
fn start_hotspot_blocking() -> Result<HotspotStatus, DropLinkError> {
    Err(DropLinkError::Hotspot(
        "Windows Mobile Hotspot is only supported on Windows.".into(),
    ))
}
