//! Linux Wi-Fi client link identity. The same radio can also host an open
//! configuration hotspot, so a live address alone cannot authorize a browser.

#[cfg(target_os = "linux")]
pub(super) fn station(interface: &str) -> Option<u64> {
    use std::os::fd::AsRawFd;

    if interface.is_empty()
        || interface.len() >= libc::IFNAMSIZ
        || interface.contains(['/', '\0'])
        || matches!(interface, "." | "..")
    {
        return None;
    }
    let root = std::path::Path::new("/sys/class/net").join(interface);
    let read = |name: &str| {
        std::fs::read_to_string(root.join(name))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()
    };
    let changes = read("carrier_changes")?;
    let index = read("ifindex")?;
    if read("carrier")? != 1 {
        return None;
    }

    // SIOCGIWMODE is local and read-only. No packets are sent and no
    // external command or network manager is needed on the request path.
    let socket = std::net::UdpSocket::bind((std::net::Ipv4Addr::LOCALHOST, 0)).ok()?;
    let mut name = [0; libc::IFNAMSIZ];
    for (slot, byte) in name.iter_mut().zip(interface.bytes()) {
        *slot = byte as libc::c_char;
    }
    let mut request = libc::iwreq {
        ifr_ifrn: libc::__c_anonymous_iwreq { ifrn_name: name },
        u: libc::iwreq_data {
            name: [0; libc::IFNAMSIZ],
        },
    };
    // SAFETY: the socket stays open, the interface name is NUL-terminated
    // and the kernel fills the mode field of this writable iwreq on success.
    let managed = unsafe {
        libc::ioctl(socket.as_raw_fd(), libc::SIOCGIWMODE as _, &mut request) == 0
            && request.u.mode as usize == libc::IW_MODE_INFRA
    };
    if !managed || changes != read("carrier_changes")? {
        return None;
    }
    Some((u64::from(index) << 32) | u64::from(changes))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn station(_interface: &str) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn missing_or_non_wireless_interfaces_never_authorize() {
        for name in ["", "..", "../lo", "wlan0\0x", "lo", "no-such-radio-123"] {
            assert_eq!(super::station(name), None);
        }
    }
}
