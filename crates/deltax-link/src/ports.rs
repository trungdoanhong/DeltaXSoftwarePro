//! Serial port listing: what the OS reports, cleaned up for the start screen.

use deltax_contract::{Error, ErrorCode, PortInfo, PortKind, Result};
use serialport::{SerialPortInfo, SerialPortType};
use std::cmp::Ordering;
use std::collections::HashSet;

/// See [`crate::list_ports`].
pub(crate) fn list() -> Result<Vec<PortInfo>> {
    let raw = serialport::available_ports().map_err(|e| {
        Error::new(
            ErrorCode::Io,
            format!("cannot list the serial ports of this computer: {e}"),
        )
    })?;
    Ok(build_port_list(raw, cfg!(target_os = "macos")))
}

/// Pure part of [`list`]: filters, maps, removes duplicates and sorts. `macos` selects the
/// macOS naming rules (a parameter so that every platform's rules are testable everywhere).
fn build_port_list(raw: Vec<SerialPortInfo>, macos: bool) -> Vec<PortInfo> {
    let mut seen = HashSet::new();
    let mut ports: Vec<PortInfo> = raw
        .into_iter()
        // macOS shows every device twice: `/dev/tty.X` (dial-in, blocks until carrier detect)
        // and `/dev/cu.X` (call-out). Only the call-out name is useful to talk to a device.
        .filter(|p| !macos || p.port_name.starts_with("/dev/cu."))
        .filter(|p| !macos || !is_mac_system_port(&p.port_name))
        .filter(|p| !is_board_console(&p.port_name))
        .filter(|p| !p.port_name.is_empty() && seen.insert(p.port_name.clone()))
        .map(to_port_info)
        .collect();
    ports.sort_by(compare_ports);
    ports
}

/// Ports every Mac has whatever is plugged in: the Bluetooth service port and the
/// diagnostic consoles. No device can be on them, so they are left out of every list (and
/// so never probed). Paired Bluetooth devices (`cu.JBLFlip5`) stay.
fn is_mac_system_port(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    let base = base
        .strip_prefix("cu.")
        .unwrap_or(base)
        .to_ascii_lowercase();
    base == "bluetooth-incoming-port" || base == "debug-console" || base.starts_with("wlan-debug")
}

/// The debug console of a single-board computer: `ttyFIQ0` on Rockchip boards (Radxa
/// ROCK, Orange Pi 5…) carries the boot log and a login shell, and only root may open it. No
/// device can be on it, so it is left out of every list (and so never probed); on a
/// Radxa ROCK 5C the start screen showed it as a device the system refused.
fn is_board_console(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    base.strip_prefix("ttyFIQ")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn to_port_info(p: SerialPortInfo) -> PortInfo {
    let name = p.port_name;
    let short = short_name(&name);
    match p.port_type {
        SerialPortType::UsbPort(usb) => {
            let manufacturer = clean(usb.manufacturer);
            let product = clean(usb.product);
            let known = product
                .as_deref()
                .or(manufacturer.as_deref())
                .or_else(|| usb_chip(usb.vid, usb.pid));
            PortInfo {
                label: label(known, short),
                kind: PortKind::Usb,
                vid: Some(usb.vid),
                pid: Some(usb.pid),
                serial_number: clean(usb.serial_number),
                manufacturer,
                product,
                name,
            }
        }
        other => {
            let kind = match guess_kind(&name) {
                PortKind::Unknown => match other {
                    SerialPortType::BluetoothPort => PortKind::Bluetooth,
                    // macOS reports every port that is neither USB nor Bluetooth as "PCI":
                    // these are the computer's own ports.
                    SerialPortType::PciPort => PortKind::Builtin,
                    _ => PortKind::Unknown,
                },
                guessed => guessed,
            };
            let hint = match kind {
                PortKind::Bluetooth => Some("Bluetooth"),
                PortKind::Virtual => Some("Virtual port"),
                _ => None,
            };
            PortInfo {
                label: label(hint, short),
                kind,
                name,
                ..PortInfo::default()
            }
        }
    }
}

/// Classifies a port by its name where the OS does not say (or says too little).
fn guess_kind(name: &str) -> PortKind {
    // "prefix" followed only by digits, e.g. `ttyS0`, `CNCA1`.
    fn numbered(base: &str, prefix: &str) -> bool {
        base.strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }

    let exact = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let lower = name.to_ascii_lowercase();
    let base = lower.rsplit(['/', '\\']).next().unwrap_or(&lower);
    // macOS call-out names: "cu.Bluetooth-Incoming-Port" → "bluetooth-incoming-port".
    let base = base.strip_prefix("cu.").unwrap_or(base);

    if base.contains("bluetooth") || base.starts_with("rfcomm") {
        PortKind::Bluetooth
    } else if base.contains("debug-console") || base.starts_with("wlan-debug") {
        // Diagnostic ports of the Mac itself.
        PortKind::Builtin
    } else if numbered(exact, "ttyS") || numbered(exact, "ttyAMA") {
        // Linux on-board UARTs. (Case matters: `ttys012` is a macOS pseudo terminal.)
        PortKind::Builtin
    } else if lower.starts_with("/dev/pts/")
        || numbered(base, "ttys")
        || base.starts_with("pty")
        || base.starts_with("tnt") // tty0tty null modem
        || base.starts_with("vcom")
        || base.contains("virtual")
        || numbered(base, "cnca") // com0com pairs
        || numbered(base, "cncb")
    {
        PortKind::Virtual
    } else {
        PortKind::Unknown
    }
}

/// `"/dev/cu.usbserial-0001"` → `"usbserial-0001"`, `"/dev/ttyUSB0"` → `"ttyUSB0"`,
/// `"COM3"` → `"COM3"`.
fn short_name(name: &str) -> &str {
    let base = name.strip_prefix("/dev/").unwrap_or(name);
    let base = base.strip_prefix("cu.").unwrap_or(base);
    if base.is_empty() {
        name
    } else {
        base
    }
}

/// `"<what it is> (<port>)"`, or just the port when nothing is known. Never empty.
fn label(known: Option<&str>, short: &str) -> String {
    let Some(text) = known else {
        return short.to_string();
    };
    let (text_lower, short_lower) = (text.to_ascii_lowercase(), short.to_ascii_lowercase());
    if text_lower.contains(&short_lower) {
        // Windows already puts the port in the device name: "USB-SERIAL CH340 (COM5)".
        text.to_string()
    } else if short_lower.contains(&text_lower) {
        // "Bluetooth-Incoming-Port" needs no "Bluetooth" in front.
        short.to_string()
    } else {
        format!("{text} ({short})")
    }
}

/// USB strings come padded with spaces or NULs from some drivers; empty means unknown.
fn clean(s: Option<String>) -> Option<String> {
    s.map(|s| {
        s.trim_matches(|c: char| c.is_whitespace() || c.is_control())
            .to_string()
    })
    .filter(|s| !s.is_empty())
}

/// The USB-serial bridge behind a port, for devices that report no product or manufacturer
/// text (common with CH340 clones).
fn usb_chip(vid: u16, pid: u16) -> Option<&'static str> {
    Some(match (vid, pid) {
        (0x1A86, 0x7523 | 0x7522 | 0x5523) => "USB Serial (CH340)",
        (0x1A86, 0x55D3 | 0x55D4) => "USB Serial (CH343)",
        (0x1A86, _) => "USB Serial (WCH)",
        (0x10C4, 0xEA60 | 0xEA70 | 0xEA71) => "USB Serial (CP210x)",
        (0x0403, _) => "USB Serial (FTDI)",
        (0x067B, _) => "USB Serial (PL2303)",
        (0x2341 | 0x2A03, _) => "Arduino",
        (0x0483, 0x5740) => "STM32 Virtual COM Port",
        (0x16C0, 0x0483) => "Teensy USB Serial",
        (0x303A, _) => "Espressif USB Serial",
        (0x2E8A, _) => "Raspberry Pi Pico",
        _ => return None,
    })
}

/// USB ports first (that is where robots are), then natural name order.
fn compare_ports(a: &PortInfo, b: &PortInfo) -> Ordering {
    let rank = |p: &PortInfo| u8::from(p.kind != PortKind::Usb);
    rank(a)
        .cmp(&rank(b))
        .then_with(|| natural_cmp(&a.name, &b.name))
}

/// Case-insensitive comparison where digit runs compare as numbers, so `COM2` < `COM10`
/// and `ttyUSB2` < `ttyUSB10`.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take_number = |it: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                    let mut digits = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        it.next();
                    }
                    digits
                };
                let na = take_number(&mut ai);
                let nb = take_number(&mut bi);
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serialport::UsbPortInfo;
    use std::time::{Duration, Instant};

    fn usb(
        name: &str,
        vid: u16,
        pid: u16,
        manufacturer: Option<&str>,
        product: Option<&str>,
    ) -> SerialPortInfo {
        SerialPortInfo {
            port_name: name.into(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid,
                pid,
                serial_number: Some(" 0001\0".into()),
                manufacturer: manufacturer.map(Into::into),
                product: product.map(Into::into),
            }),
        }
    }

    fn plain(name: &str, port_type: SerialPortType) -> SerialPortInfo {
        SerialPortInfo {
            port_name: name.into(),
            port_type,
        }
    }

    fn names(ports: &[PortInfo]) -> Vec<&str> {
        ports.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn macos_lists_only_call_out_ports() {
        let raw = vec![
            plain("/dev/tty.Bluetooth-Incoming-Port", SerialPortType::PciPort),
            plain("/dev/cu.Bluetooth-Incoming-Port", SerialPortType::PciPort),
            plain("/dev/tty.debug-console", SerialPortType::PciPort),
            plain("/dev/cu.debug-console", SerialPortType::PciPort),
            plain("/dev/cu.wlan-debug", SerialPortType::PciPort),
            usb("/dev/tty.usbserial-10", 0x1A86, 0x7523, None, None),
            usb("/dev/cu.usbserial-10", 0x1A86, 0x7523, None, None),
            usb(
                "/dev/cu.usbmodem1101",
                0x2341,
                0x0042,
                Some("Arduino (www.arduino.cc)"),
                Some("Arduino Mega 2560"),
            ),
            plain("/dev/cu.JBLFlip5", SerialPortType::BluetoothPort),
            plain("/dev/tty.lonely", SerialPortType::Unknown),
        ];
        let ports = build_port_list(raw, true);
        assert_eq!(
            names(&ports),
            [
                "/dev/cu.usbmodem1101",
                "/dev/cu.usbserial-10",
                "/dev/cu.JBLFlip5",
            ]
        );

        assert_eq!(ports[0].kind, PortKind::Usb);
        assert_eq!(ports[0].label, "Arduino Mega 2560 (usbmodem1101)");
        assert_eq!(ports[0].vid, Some(0x2341));
        assert_eq!(ports[0].pid, Some(0x0042));
        assert_eq!(ports[0].serial_number.as_deref(), Some("0001"));
        assert_eq!(
            ports[0].manufacturer.as_deref(),
            Some("Arduino (www.arduino.cc)")
        );
        assert_eq!(ports[0].product.as_deref(), Some("Arduino Mega 2560"));

        // No USB strings: the bridge chip is named from its ids.
        assert_eq!(ports[1].label, "USB Serial (CH340) (usbserial-10)");
        assert_eq!(ports[1].product, None);

        // The Mac's own ports are gone; a paired Bluetooth device stays.
        assert_eq!(ports[2].kind, PortKind::Bluetooth);
        assert_eq!(ports[2].label, "Bluetooth (JBLFlip5)");
    }

    #[test]
    fn mac_system_ports_are_named_exactly() {
        for name in [
            "/dev/cu.Bluetooth-Incoming-Port",
            "/dev/cu.debug-console",
            "/dev/cu.wlan-debug",
        ] {
            assert!(is_mac_system_port(name), "{name}");
        }
        for name in [
            "/dev/cu.usbserial-3130",
            "/dev/cu.JBLFlip5",
            "/dev/cu.HC-05-DevB",
            "/dev/cu.debug-console-robot",
        ] {
            assert!(!is_mac_system_port(name), "{name}");
        }
        // Other systems keep every port, whatever its name.
        let raw = vec![plain("/dev/debug-console", SerialPortType::PciPort)];
        assert_eq!(build_port_list(raw, false).len(), 1);
    }

    #[test]
    fn linux_ports_usb_first_in_natural_order() {
        let raw = vec![
            plain("/dev/ttyS0", SerialPortType::PciPort),
            usb("/dev/ttyUSB10", 0x1A86, 0x7523, None, Some("USB Serial")),
            usb("/dev/ttyUSB2", 0x0403, 0x6001, Some("FTDI"), None),
            usb("/dev/ttyACM0", 0x0483, 0x5740, None, None),
            plain("/dev/ttyS0", SerialPortType::PciPort),
            plain("/dev/rfcomm0", SerialPortType::BluetoothPort),
            plain("/dev/ttyAMA0", SerialPortType::Unknown),
            plain("/dev/pts/4", SerialPortType::Unknown),
        ];
        let ports = build_port_list(raw, false);
        assert_eq!(
            names(&ports),
            [
                "/dev/ttyACM0",
                "/dev/ttyUSB2",
                "/dev/ttyUSB10",
                "/dev/pts/4",
                "/dev/rfcomm0",
                "/dev/ttyAMA0",
                "/dev/ttyS0",
            ]
        );
        assert_eq!(ports[0].label, "STM32 Virtual COM Port (ttyACM0)");
        assert_eq!(ports[1].label, "FTDI (ttyUSB2)");
        assert_eq!(ports[2].label, "USB Serial (ttyUSB10)");
        assert_eq!(ports[3].kind, PortKind::Virtual);
        assert_eq!(ports[3].label, "Virtual port (pts/4)");
        assert_eq!(ports[4].kind, PortKind::Bluetooth);
        assert_eq!(ports[5].kind, PortKind::Builtin);
        assert_eq!(ports[6].kind, PortKind::Builtin);
        assert_eq!(ports[6].label, "ttyS0");
    }

    /// A Radxa ROCK 5C lists its Rockchip debug console next to the USB adapters.
    #[test]
    fn board_consoles_are_left_out() {
        let raw = vec![
            plain("/dev/ttyFIQ0", SerialPortType::Unknown),
            usb("/dev/ttyUSB0", 0x1A86, 0x7523, None, None),
            plain("/dev/ttyS4", SerialPortType::Unknown),
            plain("/dev/ttyFIQ", SerialPortType::Unknown),
        ];
        let ports = build_port_list(raw, false);
        assert_eq!(names(&ports), ["/dev/ttyUSB0", "/dev/ttyFIQ", "/dev/ttyS4"]);
        assert!(is_board_console("/dev/ttyFIQ0"));
        assert!(is_board_console("ttyFIQ12"));
        assert!(!is_board_console("/dev/ttyFIQx"));
        assert!(!is_board_console("/dev/ttyS0"));
    }

    #[test]
    fn windows_ports() {
        let raw = vec![
            plain("COM10", SerialPortType::Unknown),
            usb(
                "COM5",
                0x1A86,
                0x7523,
                Some("wch.cn"),
                Some("USB-SERIAL CH340 (COM5)"),
            ),
            plain("COM1", SerialPortType::PciPort),
            plain("CNCA0", SerialPortType::Unknown),
            plain("COM3", SerialPortType::BluetoothPort),
            usb("COM12", 0x1234, 0x5678, None, None),
        ];
        let ports = build_port_list(raw, false);
        assert_eq!(
            names(&ports),
            ["COM5", "COM12", "CNCA0", "COM1", "COM3", "COM10"]
        );
        // The Windows device name already ends with the port: it is not repeated.
        assert_eq!(ports[0].label, "USB-SERIAL CH340 (COM5)");
        // Unknown USB device without strings: the port name alone.
        assert_eq!(ports[1].label, "COM12");
        assert_eq!(ports[1].kind, PortKind::Usb);
        assert_eq!(ports[2].kind, PortKind::Virtual);
        assert_eq!(ports[3].kind, PortKind::Builtin);
        assert_eq!(ports[4].kind, PortKind::Bluetooth);
        assert_eq!(ports[4].label, "Bluetooth (COM3)");
        assert_eq!(ports[5].kind, PortKind::Unknown);
        assert_eq!(ports[5].label, "COM10");
    }

    #[test]
    fn labels_are_never_empty() {
        let raw = vec![
            usb("COM7", 1, 2, Some("  "), Some("\0")),
            plain("/dev/", SerialPortType::Unknown),
            plain("x", SerialPortType::Unknown),
            plain("", SerialPortType::Unknown),
        ];
        let ports = build_port_list(raw, false);
        assert_eq!(ports.len(), 3);
        for port in &ports {
            assert!(!port.label.trim().is_empty(), "empty label for {port:?}");
        }
        assert_eq!(ports[0].manufacturer, None);
        assert_eq!(ports[0].product, None);
    }

    #[test]
    fn helpers() {
        assert_eq!(guess_kind("/dev/ttys004"), PortKind::Virtual);
        assert_eq!(guess_kind("/dev/ttyS4"), PortKind::Builtin);
        assert_eq!(guess_kind("/dev/tnt0"), PortKind::Virtual);
        assert_eq!(guess_kind("COM5"), PortKind::Unknown);
        assert_eq!(guess_kind("/dev/cu.usbserial-1"), PortKind::Unknown);
        assert_eq!(guess_kind("/dev/cu.wlan-debug"), PortKind::Builtin);
        assert_eq!(short_name("/dev/cu.usbserial-1"), "usbserial-1");
        assert_eq!(short_name("COM3"), "COM3");
        assert_eq!(natural_cmp("COM9", "COM10"), Ordering::Less);
        assert_eq!(natural_cmp("com1", "COM1"), Ordering::Greater);
        assert_eq!(natural_cmp("a01", "a1"), Ordering::Less);
    }

    /// Only enumerates: no port is opened and nothing is written.
    #[test]
    fn real_listing_is_quick_and_well_formed() {
        let started = Instant::now();
        let ports = list().expect("listing the ports of this machine");
        let elapsed = started.elapsed();
        assert!(elapsed < Duration::from_secs(3), "listing took {elapsed:?}");
        for port in &ports {
            assert!(!port.name.is_empty());
            assert!(!port.label.is_empty());
            if cfg!(target_os = "macos") {
                assert!(port.name.starts_with("/dev/cu."), "{}", port.name);
            }
        }
        let mut sorted = ports.clone();
        sorted.sort_by(compare_ports);
        assert_eq!(ports, sorted);
    }
}
