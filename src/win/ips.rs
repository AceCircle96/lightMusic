//! Local IPv4 addresses the phone might reach this laptop on
//! (LAN Wi-Fi first, Tailscale 100.x included), mirroring
//! SimpMusic's reachableAddresses().

use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};

pub fn local_ipv4s() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    unsafe {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size: u32 = 16 * 1024;
        let mut buf: Vec<u8> = vec![0; size as usize];
        let mut ret = GetAdaptersAddresses(
            AF_INET.0 as u32,
            flags,
            None,
            Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
            &mut size,
        );
        if ret == 111 {
            // ERROR_BUFFER_OVERFLOW
            buf = vec![0; size as usize];
            ret = GetAdaptersAddresses(
                AF_INET.0 as u32,
                flags,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut size,
            );
        }
        if ret == 0 {
            let mut adapter = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !adapter.is_null() {
                let a = &*adapter;
                // OperStatus 1 = IfOperStatusUp
                if a.OperStatus.0 == 1 {
                    let mut unicast = a.FirstUnicastAddress;
                    while !unicast.is_null() {
                        let sockaddr = (*unicast).Address.lpSockaddr;
                        if !sockaddr.is_null() && (*sockaddr).sa_family == AF_INET {
                            let sin = &*(sockaddr as *const SOCKADDR_IN);
                            let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.S_un.S_addr));
                            if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() {
                                let s = ip.to_string();
                                if !out.contains(&s) {
                                    out.push(s);
                                }
                            }
                        }
                        unicast = (*unicast).Next;
                    }
                }
                adapter = a.Next;
            }
        }
    }
    if out.is_empty() {
        // Fallback: the address the OS would use to reach the internet.
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
            if sock.connect("8.8.8.8:80").is_ok() {
                if let Ok(addr) = sock.local_addr() {
                    out.push(addr.ip().to_string());
                }
            }
        }
    }
    // LAN addresses first, Tailscale (100.64.0.0/10) after.
    out.sort_by_key(|ip| {
        if ip.starts_with("100.") {
            1
        } else {
            0
        }
    });
    out
}

pub fn computer_name() -> String {
    use windows::Win32::System::WindowsProgramming::GetComputerNameW;
    unsafe {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        if GetComputerNameW(Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut len).is_ok() {
            let s = String::from_utf16_lossy(&buf[..len as usize]);
            if !s.trim().is_empty() {
                return s;
            }
        }
    }
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "lightMusic".into())
}
