//! Which serial port each device of the project is on now.
//!
//! A port name follows the USB socket (`/dev/cu.usbserial-1140`) and the computer (`COM5`),
//! so the saved one may be gone or hold another device. What tells a device apart:
//!
//! 1. the serial number of its USB adapter, when the adapter has one;
//! 2. else what the device says it is (the probe: handshake and model), with the adapter's
//!    VID/PID when one was remembered.
//!
//! A device is placed only when that is unambiguous: on its saved port when that port
//! still answers like it, else on the one port that answers like it. Two identical robots
//! on adapters without serial numbers that both moved cannot be told apart: they are left
//! for the user to connect once by hand (which saves their ports again).

use deltax_contract::{DeviceConfig, DeviceId, LinkConfig, PortInfo, ProbeResult, UsbIdentity};

/// A free serial port and what answered on it (`None`: not probed, or nothing answered).
pub(crate) struct Seen {
    pub port: PortInfo,
    pub probe: Option<ProbeResult>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Plan {
    /// Connect on this port.
    Port(String),
    /// No free port answers like the device.
    NotFound,
    /// Several ports answer like it; nothing tells which is which.
    Ambiguous(Vec<String>),
}

/// The ports worth asking what they are, for `devices`: their saved ports and ports with a
/// remembered adapter; every USB port when some device has no adapter remembered.
/// `known_only` ("Check new ports automatically" is off): only the saved ports and those with
/// the very adapter of a device, told by its serial number.
pub(crate) fn worth_probing(devices: &[DeviceConfig], port: &PortInfo, known_only: bool) -> bool {
    use deltax_contract::PortKind;
    if known_only {
        return devices.iter().any(|d| {
            saved_port(d) == Some(port.name.as_str())
                || d.usb.as_ref().is_some_and(|usb| {
                    usb.serial_number.is_some()
                        && usb.serial_number == port.serial_number
                        && same_adapter_model(usb, port)
                })
        });
    }
    if !matches!(port.kind, PortKind::Usb | PortKind::Unknown) {
        return devices
            .iter()
            .any(|d| saved_port(d) == Some(port.name.as_str()));
    }
    devices.iter().any(|d| {
        saved_port(d) == Some(port.name.as_str())
            || match &d.usb {
                Some(usb) => same_adapter_model(usb, port),
                None => true,
            }
    })
}

/// Place every serial device of `devices` on one of `ports` (the free ones).
pub(crate) fn plan(devices: &[DeviceConfig], ports: &[Seen]) -> Vec<(DeviceId, Plan)> {
    let mut placed: Vec<(usize, usize)> = Vec::new();
    let free = |placed: &[(usize, usize)], d: usize, p: usize| {
        !placed.iter().any(|&(pd, pp)| pd == d || pp == p)
    };

    // 1. An adapter's serial number names one unit.
    for (d, device) in devices.iter().enumerate() {
        let Some(serial) = device.usb.as_ref().and_then(|u| u.serial_number.as_deref()) else {
            continue;
        };
        if let Some(p) = ports.iter().position(|seen| {
            seen.port.serial_number.as_deref() == Some(serial)
                && device
                    .usb
                    .as_ref()
                    .is_some_and(|u| same_adapter_model(u, &seen.port))
                && seen
                    .probe
                    .as_ref()
                    .is_none_or(|probe| answers_as(probe, device))
        }) {
            if free(&placed, d, p) {
                placed.push((d, p));
            }
        }
    }

    // 2. Its saved port, when that still answers like it.
    for (d, device) in devices.iter().enumerate() {
        let Some(saved) = saved_port(device) else {
            continue;
        };
        if let Some(p) = ports.iter().position(|seen| seen.port.name == saved) {
            if free(&placed, d, p) && fits(device, &ports[p]) {
                placed.push((d, p));
            }
        }
    }

    // 3. The one port that answers like it, when it answers like no other device left.
    loop {
        let mut progress = false;
        for (d, device) in devices.iter().enumerate() {
            if placed.iter().any(|&(pd, _)| pd == d) {
                continue;
            }
            let candidates: Vec<usize> = (0..ports.len())
                .filter(|&p| free(&placed, d, p) && fits(device, &ports[p]))
                .collect();
            let [p] = candidates[..] else {
                continue;
            };
            let rivals = devices.iter().enumerate().any(|(other, rival)| {
                other != d && !placed.iter().any(|&(pd, _)| pd == other) && fits(rival, &ports[p])
            });
            if !rivals {
                placed.push((d, p));
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }

    devices
        .iter()
        .enumerate()
        .map(|(d, device)| {
            let plan = match placed.iter().find(|&&(pd, _)| pd == d) {
                Some(&(_, p)) => Plan::Port(ports[p].port.name.clone()),
                None => {
                    let mut names: Vec<String> = (0..ports.len())
                        .filter(|&p| {
                            !placed.iter().any(|&(_, pp)| pp == p) && fits(device, &ports[p])
                        })
                        .map(|p| ports[p].port.name.clone())
                        .collect();
                    names.sort();
                    if names.is_empty() {
                        Plan::NotFound
                    } else {
                        Plan::Ambiguous(names)
                    }
                }
            };
            (device.id.clone(), plan)
        })
        .collect()
}

/// The adapter on `port`, when the OS tells its VID and PID.
pub(crate) fn adapter(port: &PortInfo) -> Option<UsbIdentity> {
    Some(UsbIdentity {
        vid: port.vid?,
        pid: port.pid?,
        serial_number: port
            .serial_number
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    })
}

fn saved_port(device: &DeviceConfig) -> Option<&str> {
    match &device.link {
        LinkConfig::Serial { port, .. } => Some(port),
        _ => None,
    }
}

fn same_adapter_model(usb: &UsbIdentity, port: &PortInfo) -> bool {
    port.vid == Some(usb.vid) && port.pid == Some(usb.pid)
}

/// What answered is this kind of device, and this model when the reply tells the model.
fn answers_as(probe: &ProbeResult, device: &DeviceConfig) -> bool {
    probe.kind == device.kind
        && probe
            .profile
            .as_deref()
            .is_none_or(|profile| profile == device.profile)
}

/// The port answers like `device`, on the adapter it was last seen on (model, and unit when
/// both have a serial number).
fn fits(device: &DeviceConfig, seen: &Seen) -> bool {
    let Some(probe) = &seen.probe else {
        return false;
    };
    if !answers_as(probe, device) {
        return false;
    }
    match &device.usb {
        None => true,
        Some(usb) => {
            same_adapter_model(usb, &seen.port)
                && match (&usb.serial_number, adapter(&seen.port)) {
                    (
                        Some(mine),
                        Some(UsbIdentity {
                            serial_number: Some(theirs),
                            ..
                        }),
                    ) => *mine == theirs,
                    _ => true,
                }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deltax_contract::{DeviceIdentity, DeviceKind, DeviceOptions, PortKind};

    const CH340: (u16, u16) = (0x1a86, 0x7523);
    const FTDI: (u16, u16) = (0x0403, 0x6001);

    fn device(
        id: &str,
        profile: &str,
        port: &str,
        usb: Option<(u16, u16, Option<&str>)>,
    ) -> DeviceConfig {
        DeviceConfig {
            id: id.into(),
            name: id.into(),
            kind: kind_of(profile),
            profile: profile.into(),
            link: LinkConfig::Serial {
                port: port.into(),
                baud: 115_200,
            },
            auto_connect: true,
            options: DeviceOptions::default(),
            usb: usb.map(|(vid, pid, serial)| UsbIdentity {
                vid,
                pid,
                serial_number: serial.map(str::to_string),
            }),
        }
    }

    fn kind_of(profile: &str) -> DeviceKind {
        if profile.contains("conveyor") {
            DeviceKind::Conveyor
        } else {
            DeviceKind::Robot
        }
    }

    fn port(name: &str, usb: (u16, u16), serial: Option<&str>, answers: Option<&str>) -> Seen {
        Seen {
            port: PortInfo {
                name: name.into(),
                label: name.into(),
                kind: PortKind::Usb,
                vid: Some(usb.0),
                pid: Some(usb.1),
                serial_number: serial.map(str::to_string),
                manufacturer: None,
                product: None,
            },
            probe: answers.map(|profile| ProbeResult {
                link: LinkConfig::Serial {
                    port: name.into(),
                    baud: 115_200,
                },
                kind: kind_of(profile),
                profile: Some(profile.into()),
                identity: DeviceIdentity::default(),
            }),
        }
    }

    fn plans(devices: &[DeviceConfig], ports: &[Seen]) -> Vec<Plan> {
        plan(devices, ports).into_iter().map(|(_, p)| p).collect()
    }

    fn on(name: &str) -> Plan {
        Plan::Port(name.into())
    }

    #[test]
    fn devices_still_on_their_ports_stay_there() {
        let devices = [
            device("robot1", "delta-x-2", "/dev/cu.usbserial-1140", None),
            device(
                "conveyor1",
                "desktop-conveyor",
                "/dev/cu.usbserial-1110",
                None,
            ),
        ];
        let ports = [
            port(
                "/dev/cu.usbserial-1110",
                CH340,
                None,
                Some("desktop-conveyor"),
            ),
            port("/dev/cu.usbserial-1140", CH340, None, Some("delta-x-2")),
        ];
        assert_eq!(
            plans(&devices, &ports),
            [on("/dev/cu.usbserial-1140"), on("/dev/cu.usbserial-1110")]
        );
    }

    #[test]
    fn a_robot_and_a_conveyor_on_the_same_adapter_model_are_told_apart_by_what_they_say() {
        // Another computer: other port names, the same CH340 adapters without serial numbers.
        let devices = [
            device(
                "robot1",
                "delta-x-2",
                "/dev/cu.usbserial-1140",
                Some((CH340.0, CH340.1, None)),
            ),
            device(
                "conveyor1",
                "desktop-conveyor",
                "/dev/cu.usbserial-1110",
                Some((CH340.0, CH340.1, None)),
            ),
        ];
        let ports = [
            port("COM3", CH340, None, Some("desktop-conveyor")),
            port("COM7", CH340, None, Some("delta-x-2")),
        ];
        assert_eq!(plans(&devices, &ports), [on("COM7"), on("COM3")]);
    }

    #[test]
    fn two_devices_that_swapped_sockets_swap_ports() {
        let devices = [
            device("robot1", "delta-x-2", "A", None),
            device("conveyor1", "x-conveyor", "B", None),
        ];
        let ports = [
            port("A", CH340, None, Some("x-conveyor")),
            port("B", CH340, None, Some("delta-x-2")),
        ];
        assert_eq!(plans(&devices, &ports), [on("B"), on("A")]);
    }

    #[test]
    fn a_serial_number_names_the_unit_even_among_identical_robots() {
        let devices = [
            device(
                "left",
                "delta-x-2",
                "COM3",
                Some((FTDI.0, FTDI.1, Some("A1"))),
            ),
            device(
                "right",
                "delta-x-2",
                "COM4",
                Some((FTDI.0, FTDI.1, Some("B2"))),
            ),
        ];
        let ports = [
            port("COM9", FTDI, Some("B2"), Some("delta-x-2")),
            port("COM8", FTDI, Some("A1"), Some("delta-x-2")),
        ];
        assert_eq!(plans(&devices, &ports), [on("COM8"), on("COM9")]);
    }

    #[test]
    fn identical_robots_that_both_moved_are_not_guessed() {
        let devices = [
            device("left", "delta-x-2", "A", Some((CH340.0, CH340.1, None))),
            device("right", "delta-x-2", "B", Some((CH340.0, CH340.1, None))),
        ];
        let ports = [
            port("C", CH340, None, Some("delta-x-2")),
            port("D", CH340, None, Some("delta-x-2")),
        ];
        let both = Plan::Ambiguous(vec!["C".into(), "D".into()]);
        assert_eq!(plans(&devices, &ports), [both.clone(), both]);
    }

    #[test]
    fn one_of_two_identical_robots_on_its_port_lets_the_other_take_the_last_one() {
        let devices = [
            device("left", "delta-x-2", "A", None),
            device("right", "delta-x-2", "B", None),
        ];
        let ports = [
            port("A", CH340, None, Some("delta-x-2")),
            port("D", CH340, None, Some("delta-x-2")),
        ];
        assert_eq!(plans(&devices, &ports), [on("A"), on("D")]);
    }

    #[test]
    fn a_device_not_plugged_in_or_another_adapter_model_is_not_found() {
        let devices = [
            device("robot1", "delta-x-2", "A", Some((FTDI.0, FTDI.1, None))),
            device("conveyor1", "x-conveyor", "B", None),
        ];
        // A Delta X 2 answers, but through a CH340: not the adapter of robot1.
        let ports = [port("A", CH340, None, Some("delta-x-2"))];
        assert_eq!(plans(&devices, &ports), [Plan::NotFound, Plan::NotFound]);
    }

    #[test]
    fn a_port_where_nothing_answered_is_not_taken_even_if_it_is_the_saved_one() {
        let devices = [device("robot1", "delta-x-2", "A", None)];
        let ports = [port("A", CH340, None, None)];
        assert_eq!(plans(&devices, &ports), [Plan::NotFound]);
    }

    #[test]
    fn only_likely_ports_are_asked_what_they_are() {
        let known = [device(
            "robot1",
            "delta-x-2",
            "A",
            Some((CH340.0, CH340.1, None)),
        )];
        assert!(worth_probing(
            &known,
            &port("A", FTDI, None, None).port,
            false
        ));
        assert!(worth_probing(
            &known,
            &port("B", CH340, None, None).port,
            false
        ));
        assert!(!worth_probing(
            &known,
            &port("C", FTDI, None, None).port,
            false
        ));
        let unknown = [device("robot1", "delta-x-2", "A", None)];
        assert!(worth_probing(
            &unknown,
            &port("C", FTDI, None, None).port,
            false
        ));
    }
}
