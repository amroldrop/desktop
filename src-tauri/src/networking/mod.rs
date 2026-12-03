use std::net::{IpAddr, Ipv4Addr, TcpListener};

use crate::types::{FirewallStatus, NetworkDiagnostics, NetworkInterfaceInfo};

/// Discovers active local IPv4 network interfaces using Windows IP Helper API (`GetAdaptersAddresses`).
/// Never hardcodes `192.168.137.1`.
pub fn discover_interfaces() -> Vec<NetworkInterfaceInfo> {
    #[cfg(windows)]
    {
        discover_windows_interfaces()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(windows)]
fn discover_windows_interfaces() -> Vec<NetworkInterfaceInfo> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_INCLUDE_PREFIX, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

    let mut out = Vec::new();
    let mut buf_len: u32 = 16 * 1024;
    let mut buffer: Vec<u8> = vec![0u8; buf_len as usize];

    let flags = GAA_FLAG_INCLUDE_PREFIX;
    let mut ret = unsafe {
        GetAdaptersAddresses(
            AF_INET.0 as u32,
            flags,
            None,
            Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut buf_len,
        )
    };

    if ret == ERROR_BUFFER_OVERFLOW.0 {
        buffer.resize(buf_len as usize, 0);
        ret = unsafe {
            GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            )
        };
    }

    if ret != NO_ERROR.0 || buf_len == 0 {
        return out;
    }

    let mut current = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
    while !current.is_null() {
        let adapter = unsafe { &*current };
        let name = unsafe { pwstr_to_string(adapter.FriendlyName) };
        let description = unsafe { pwstr_to_string(adapter.Description) };
        let is_up = adapter.OperStatus == IfOperStatusUp;
        let if_type = adapter.IfType;

        let adapter_type = match if_type {
            71 => "Wi-Fi",
            6 => "Ethernet",
            24 => "Loopback",
            131 => "Tunnel",
            _ => "Other",
        }
        .to_string();

        let desc_lower = description.to_ascii_lowercase();
        let name_lower = name.to_ascii_lowercase();
        let is_wifi = if_type == 71
            || desc_lower.contains("wi-fi")
            || desc_lower.contains("wifi")
            || desc_lower.contains("wireless")
            || desc_lower.contains("wlan");

        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() {
            let ua = unsafe { &*unicast };
            let sa = ua.Address.lpSockaddr;
            if !sa.is_null() {
                let family = unsafe { (*sa).sa_family };
                if family == AF_INET {
                    let sin = unsafe { &*(sa as *const SOCKADDR_IN) };
                    let bytes = unsafe { sin.sin_addr.S_un.S_un_b };
                    let ip = Ipv4Addr::new(bytes.s_b1, bytes.s_b2, bytes.s_b3, bytes.s_b4);
                    let octets = ip.octets();

                    // Skip loopback 127.x.x.x
                    if !ip.is_loopback() {
                        let is_apipa = octets[0] == 169 && octets[1] == 254;
                        let is_hotspot_likely = !is_apipa
                            && (name_lower.starts_with("local area connection*")
                                || desc_lower.contains("wi-fi direct virtual adapter")
                                || desc_lower.contains("microsoft hosted network")
                                || desc_lower.contains("ics")
                                || (octets[0] == 192 && octets[1] == 168 && octets[2] == 137));

                        out.push(NetworkInterfaceInfo {
                            name: name.clone(),
                            description: description.clone(),
                            adapter_type: adapter_type.clone(),
                            ipv4: ip.to_string(),
                            prefix_length: ua.OnLinkPrefixLength,
                            is_hotspot_likely,
                            is_wifi,
                            is_up,
                        });
                    }
                }
            }
            unicast = ua.Next;
        }

        current = adapter.Next;
    }

    sort_interfaces(&mut out);
    out
}

fn is_virtual_or_tunnel(iface: &NetworkInterfaceInfo) -> bool {
    if iface.is_hotspot_likely {
        return false;
    }
    let name = iface.name.to_ascii_lowercase();
    let desc = iface.description.to_ascii_lowercase();
    iface.adapter_type == "Tunnel"
        || name.starts_with("vethernet")
        || name.contains("tun")
        || name.contains("tap")
        || desc.contains("hyper-v")
        || desc.contains("wintun")
        || desc.contains("wireguard")
        || desc.contains("wiresock")
        || desc.contains("tap-windows")
        || desc.contains("openvpn")
        || desc.contains("fortinet")
        || desc.contains("vmware")
        || desc.contains("virtualbox")
        || desc.contains("docker")
        || desc.contains("wsl")
}

pub fn sort_interfaces(interfaces: &mut [NetworkInterfaceInfo]) {
    // Sort candidates: Up & hotspot-likely first, then Up & Wi-Fi, then Up physical Ethernet/LAN,
    // then Up virtual/tunnel, then Up APIPA, then Down hotspot-likely, then rest.
    interfaces.sort_by_key(|iface| {
        let is_apipa = iface.ipv4.starts_with("169.254.");
        let is_virtual = is_virtual_or_tunnel(iface);
        let rank = match (
            iface.is_up,
            iface.is_hotspot_likely,
            iface.is_wifi,
            is_virtual,
            is_apipa,
        ) {
            (true, true, _, _, false) => 0,
            (true, false, true, false, false) => 1,
            (true, false, false, false, false) => 2,
            (true, false, _, true, false) => 3,
            (true, _, _, _, true) => 4,
            (false, true, _, _, false) => 5,
            _ => 6,
        };
        (rank, iface.name.clone())
    });
}

#[cfg(windows)]
unsafe fn pwstr_to_string(ptr: windows::core::PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    ptr.to_string().unwrap_or_default()
}

/// Selects the best active local IPv4 address from discovered interfaces.
pub fn select_best_host(interfaces: &[NetworkInterfaceInfo]) -> Option<String> {
    let mut sorted = interfaces.to_vec();
    sort_interfaces(&mut sorted);
    sorted
        .into_iter()
        .find(|i| i.is_up && !i.ipv4.starts_with("169.254."))
        .map(|i| i.ipv4)
}

/// Checks if a TCP port can be bound on `0.0.0.0:<port>`.
/// When `already_bound_by_us` is true, reports true without attempting a conflicting bind.
pub fn is_port_bindable(port: u16, already_bound_by_us: bool) -> bool {
    if already_bound_by_us {
        return true;
    }
    TcpListener::bind((IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)).is_ok()
}

/// Inspects Windows Defender Firewall profile state and returns actionable reachability diagnostics.
pub fn inspect_firewall_diagnostics(
    port: u16,
    selected_host: Option<&str>,
    discovered_interfaces: &[NetworkInterfaceInfo],
) -> (FirewallStatus, String, Vec<String>) {
    let mut hints = vec![
        "Ensure your Android device is connected to your Windows Mobile Hotspot Wi-Fi network.".to_string(),
        format!("AmrolDrop listens on TCP port {port} over TLS (HTTPS + WebSocket)."),
    ];
    if let Some(host) = selected_host {
        hints.push(format!("Detected active host IPv4: {host}:{port}"));
    } else {
        hints.push("No active non-loopback IPv4 adapter was detected yet. Enable Windows Mobile Hotspot or connect Wi-Fi.".to_string());
    }

    let active_vpns: Vec<String> = discovered_interfaces
        .iter()
        .filter(|i| i.is_up && is_virtual_or_tunnel(i) && !i.name.to_ascii_lowercase().starts_with("vethernet"))
        .map(|i| format!("{} ({})", i.name, i.ipv4))
        .collect();
    if !active_vpns.is_empty() {
        hints.push(format!(
            "Active VPN/tunnel adapter detected ({}). If Android times out connecting, pause or disconnect the VPN on Windows/Android.",
            active_vpns.join(", ")
        ));
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let output = std::process::Command::new("netsh")
            .args(["advfirewall", "show", "allprofiles", "state"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        let rule_output = std::process::Command::new("netsh")
            .args(["advfirewall", "firewall", "show", "rule", "name=DropLink", "verbose"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        let port_str = port.to_string();
        let has_explicit_rule = rule_output
            .ok()
            .filter(|o| o.status.success())
            .map(|o| {
                let text = String::from_utf8_lossy(&o.stdout);
                let upper = text.to_ascii_uppercase();
                let enabled = upper.contains("ENABLED:") && upper.contains("YES");
                let inbound_allow = upper.contains("DIRECTION:") && upper.contains("IN") && upper.contains("ALLOW");
                let port_match = text.contains(&port_str) || upper.contains("LOCALPORT:            ANY") || upper.contains("LOCALPORT: ANY");
                enabled && inbound_allow && port_match
            })
            .unwrap_or(false);

        match output {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                let firewall_on = stdout.to_ascii_uppercase().contains("ON");
                if !firewall_on || has_explicit_rule {
                    let msg = if has_explicit_rule {
                        format!("Windows Defender Firewall allows inbound DropLink connections on TCP port {port}.")
                    } else {
                        "Windows Defender Firewall is currently disabled across inspected profiles.".to_string()
                    };
                    return (FirewallStatus::Ok, msg, hints);
                }
                hints.push(
                    format!("Windows Defender Firewall is ON (Windows Mobile Hotspot defaults to the Public profile). Click 'Allow in Firewall' in DropLink or run as Admin: New-NetFirewallRule -DisplayName 'DropLink' -Direction Inbound -Protocol TCP -LocalPort {port} -Profile Any -Action Allow"),
                );
                return (
                    FirewallStatus::Warning,
                    format!(
                        "Windows Defender Firewall is ON with no inbound 'DropLink' rule for port {port} — mobile connections will time out until allowed."
                    ),
                    hints,
                );
            }
            _ => {
                return (
                    FirewallStatus::Unknown,
                    "Could not query Windows Defender Firewall state automatically.".to_string(),
                    hints,
                );
            }
        }
    }

    #[cfg(not(windows))]
    {
        (
            FirewallStatus::Unknown,
            "Firewall diagnostics are only available on Windows.".to_string(),
            hints,
        )
    }
}

/// Prompts via Windows UAC to create an inbound Windows Defender Firewall allow rule
/// for DropLink's TCP port across all network profiles (including Public/Hotspot).
pub fn allow_firewall_port(port: u16) -> Result<(), crate::error::DropLinkError> {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

        let ps_cmd = format!(
            "-NoProfile -WindowStyle Hidden -Command \"netsh advfirewall firewall delete rule name='DropLink' | Out-Null; netsh advfirewall firewall add rule name='DropLink' dir=in action=allow protocol=TCP localport={port} profile=any enable=yes\""
        );
        let verb: Vec<u16> = "runas\0".encode_utf16().collect();
        let file: Vec<u16> = "powershell.exe\0".encode_utf16().collect();
        let params: Vec<u16> = format!("{ps_cmd}\0").encode_utf16().collect();

        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(file.as_ptr()),
                PCWSTR(params.as_ptr()),
                PCWSTR::null(),
                SW_HIDE,
            )
        };

        if (result.0 as isize) <= 32 {
            return Err(crate::error::DropLinkError::Network(
                "Windows UAC prompt for firewall configuration was cancelled or failed.".into(),
            ));
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = port;
        Err(crate::error::DropLinkError::Network(
            "Windows Firewall configuration is only available on Windows.".into(),
        ))
    }
}

pub fn run_diagnostics(port: u16, server_running: bool) -> NetworkDiagnostics {
    let interfaces = discover_interfaces();
    let selected_host = select_best_host(&interfaces);
    let port_bindable = is_port_bindable(port, server_running);
    let (firewall_status, firewall_message, mut reachability_hints) =
        inspect_firewall_diagnostics(port, selected_host.as_deref(), &interfaces);

    if !port_bindable {
        reachability_hints.insert(
            0,
            format!("Port {port} is already in use by another application. Choose another port in Settings."),
        );
    }

    NetworkDiagnostics {
        interfaces,
        selected_host,
        port_bindable,
        firewall_status,
        firewall_message,
        reachability_hints,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(name: &str, desc: &str, adapter_type: &str, ip: &str, hotspot: bool, wifi: bool, up: bool) -> NetworkInterfaceInfo {
        NetworkInterfaceInfo {
            name: name.to_string(),
            description: desc.to_string(),
            adapter_type: adapter_type.to_string(),
            ipv4: ip.to_string(),
            prefix_length: 24,
            is_hotspot_likely: hotspot,
            is_wifi: wifi,
            is_up: up,
        }
    }

    #[test]
    fn test_interface_ranking_prefers_hotspot_and_deprioritizes_vpn() {
        let interfaces = vec![
            iface("Local Area Connection* 10", "Microsoft Wi-Fi Direct Virtual Adapter #2", "Wi-Fi", "192.168.137.1", true, true, false),
            iface("xray_tun", "Wintun Tunnel", "Other", "172.18.0.1", false, false, true),
            iface("vEthernet (Default Switch)", "Hyper-V Virtual Ethernet Adapter", "Ethernet", "172.28.16.1", false, false, true),
            iface("Ethernet", "Intel(R) Ethernet Connection", "Ethernet", "192.168.100.5", false, false, true),
            iface("Wi-Fi", "Intel(R) Wi-Fi 6", "Wi-Fi", "169.254.144.154", false, true, true),
        ];

        // When hotspot adapter is down, real Ethernet should beat VPN/Hyper-V/APIPA
        assert_eq!(select_best_host(&interfaces).as_deref(), Some("192.168.100.5"));

        // When hotspot adapter comes up, it must rank #1
        let mut with_hotspot = interfaces.clone();
        with_hotspot[0].is_up = true;
        assert_eq!(select_best_host(&with_hotspot).as_deref(), Some("192.168.137.1"));
    }
}
