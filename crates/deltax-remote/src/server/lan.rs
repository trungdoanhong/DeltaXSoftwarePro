//! Optional direct Operator access for a trusted network or the current Wi-Fi station.
//! Sessions live in memory and never become paired devices or inherit pendant grants.
use super::*;
use if_addrs::{IfAddr, Interface};
use std::time::Instant;

const LIFETIME: u64 = 12 * 60 * 60 * 1000;
const LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LanPeer {
    ip: Ipv4Addr,
    epoch: u64,
}

struct Session {
    device: PairedDevice,
    peer: LanPeer,
}

enum Network {
    Headless(Ipv4Addr),
    Desktop(DesktopNetwork),
}

// Desktop installations must explicitly name the interface and network. An
// existing headless configuration must never opt a desktop into direct access.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DesktopNetwork {
    interface: String,
    network: String,
    hostname: String,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Link {
    ip: Ipv4Addr,
    mask: Ipv4Addr,
    station: Option<u64>,
}

impl Link {
    fn usable(&self, ip: Ipv4Addr) -> bool {
        let mask = self.mask.to_bits();
        let host = ip.to_bits() & !mask;
        matches!(ip.octets()[0], 1..=126 | 128..=223)
            && !ip.is_link_local()
            && host != 0
            && host != !mask
    }

    fn contains(&self, peer: Ipv4Addr) -> bool {
        self.usable(peer) && (peer & self.mask) == (self.ip & self.mask)
    }
}

impl DesktopNetwork {
    fn valid(&self) -> bool {
        (self.network == "wifi"
            || self
                .network
                .parse::<Ipv4Addr>()
                .is_ok_and(|ip| ip.is_private() && ip.octets()[3] == 0))
            && !self.interface.trim().is_empty()
            && self.hostname.strip_suffix(".local").is_some_and(|name| {
                (1..=63).contains(&name.len())
                    && !name.starts_with('-')
                    && !name.ends_with('-')
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    }

    fn links(
        &self,
        interfaces: impl FnOnce() -> std::io::Result<Vec<Interface>>,
        station: impl Fn(&str) -> Option<u64>,
    ) -> Vec<Link> {
        let wifi = self.network == "wifi";
        let generation = if wifi {
            let Some(id) = station(&self.interface) else {
                return Vec::new();
            };
            Some(id)
        } else {
            None
        };
        let mut links = Vec::new();
        for iface in interfaces().unwrap_or_default() {
            if iface.name != self.interface || !iface.is_oper_up() || iface.is_p2p() {
                continue;
            }
            let IfAddr::V4(v4) = iface.addr else { continue };
            let mask = v4.netmask.to_bits();
            // No default route, non-contiguous masks, point-to-point or host routes.
            if mask == 0 || mask.leading_ones() != mask.count_ones() || mask.count_ones() > 30 {
                continue;
            }
            let link = Link {
                ip: v4.ip,
                mask: v4.netmask,
                station: generation,
            };
            if link.usable(link.ip)
                && (wifi
                    || (v4.netmask == Ipv4Addr::new(255, 255, 255, 0)
                        && self.network.parse::<Ipv4Addr>() == Ok(v4.ip & v4.netmask)))
            {
                links.push(link);
            }
        }
        // Never combine an address from one association with the identity
        // of another if the radio changed mode while collecting addresses.
        if wifi && !links.is_empty() && generation != station(&self.interface) {
            return Vec::new();
        }
        links.sort_unstable();
        links
    }
}

#[derive(Default)]
struct Snapshot {
    links: Vec<Link>,
    checked: Option<Instant>,
    epoch: u64,
}

impl Snapshot {
    fn refresh(&mut self, net: &DesktopNetwork, links: Vec<Link>) {
        // A cookie issued on a previous association must not recover its
        // Engineer role even if the next router assigns the same addresses.
        if net.network == "wifi" && self.links != links {
            self.epoch += 1;
        }
        self.links = links;
        self.checked = Some(Instant::now());
    }
}

#[derive(Default)]
pub(super) struct Lan {
    network: Option<Network>,
    sessions: Mutex<HashMap<String, Session>>,
    snapshot: Mutex<Snapshot>,
}

impl Lan {
    pub fn load(data: &std::path::Path, headless: bool) -> Self {
        let Ok(bytes) = std::fs::read(data.join("lan-operator.json")) else {
            return Self::default();
        };
        let network = if headless {
            serde_json::from_slice::<Ipv4Addr>(&bytes)
                .ok()
                .filter(|ip| ip.is_private() || ip.is_loopback())
                .map(Network::Headless)
        } else {
            serde_json::from_slice::<DesktopNetwork>(&bytes)
                .ok()
                .filter(DesktopNetwork::valid)
                .map(Network::Desktop)
        };
        Self {
            network,
            ..Self::default()
        }
    }

    fn peer_with(
        &self,
        peer: Ipv4Addr,
        headers: &HeaderMap,
        port: u16,
        interfaces: impl FnOnce() -> std::io::Result<Vec<Interface>>,
        station: impl Fn(&str) -> Option<u64>,
    ) -> Option<LanPeer> {
        let host = headers.get(header::HOST)?;
        if port == 0
            || headers.get_all(header::HOST).iter().count() != 1
            || headers.get_all(header::ORIGIN).iter().count() > 1
            || !same_origin(headers)
            || [
                "forwarded",
                "x-forwarded-for",
                "x-forwarded-host",
                "x-real-ip",
            ]
            .iter()
            .any(|name| headers.contains_key(*name))
        {
            return None;
        }
        match self.network.as_ref()? {
            Network::Headless(ip) => (ip.octets()[..3] == peer.octets()[..3]
                && host == format!("{ip}:{port}").as_str())
            .then_some(LanPeer { ip: peer, epoch: 0 }),
            Network::Desktop(net) => {
                let mut current = self.snapshot.lock();
                current.refresh(net, net.links(interfaces, station));
                let by_name = host == format!("{}:{port}", net.hostname).as_str();
                let wifi = net.network == "wifi";
                if wifi && current.links.iter().any(|link| link.ip == peer) {
                    return None;
                }
                let mut matching = current.links.iter().filter(|link| {
                    link.contains(peer)
                        && (by_name || host == format!("{}:{port}", link.ip).as_str())
                });
                matching.next()?;
                if wifi && matching.next().is_some() {
                    return None;
                }
                Some(LanPeer {
                    ip: peer,
                    epoch: current.epoch,
                })
            }
        }
    }

    fn session(&self, token: &str, peer: LanPeer) -> Option<PairedDevice> {
        let sessions = self.sessions.lock();
        let s = sessions.get(token)?;
        if self.snapshot.lock().epoch != peer.epoch {
            return None;
        }
        (s.peer == peer && s.device.paired_at + LIFETIME > now_ms()).then(|| s.device.clone())
    }

    pub fn active(&self, id: &str) -> bool {
        self.active_with(id, if_addrs::get_if_addrs, wifi::station)
    }

    fn active_with(
        &self,
        id: &str,
        interfaces: impl FnOnce() -> std::io::Result<Vec<Interface>>,
        station: impl Fn(&str) -> Option<u64>,
    ) -> bool {
        let now = now_ms();
        let Some(peer) = self
            .sessions
            .lock()
            .values()
            .find(|s| s.device.id == id && s.device.paired_at + LIFETIME > now)
            .map(|s| s.peer)
        else {
            return false;
        };
        let Some(Network::Desktop(net)) = &self.network else {
            return true;
        };
        // Only event streams share a brief check. HTTP requests always refresh,
        // so an observed link change also revokes established streams immediately.
        let mut current = self.snapshot.lock();
        if current
            .checked
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            current.refresh(net, net.links(interfaces, station));
        }
        current.epoch == peer.epoch && current.links.iter().any(|link| link.contains(peer.ip))
    }
}

impl Door {
    pub(super) fn lan_peer(&self, peer: SocketAddr, headers: &HeaderMap) -> Option<LanPeer> {
        let SocketAddr::V4(peer) = peer else {
            return None;
        };
        let port = (*self.listening.lock())?;
        self.lan.peer_with(
            *peer.ip(),
            headers,
            port,
            if_addrs::get_if_addrs,
            wifi::station,
        )
    }

    pub(super) fn browser(&self, peer: SocketAddr, headers: &HeaderMap) -> Option<PairedDevice> {
        let token = cookie_token(headers)?;
        if !token.starts_with("lan-") {
            return self.store.device_for(token);
        }
        self.lan.session(token, self.lan_peer(peer, headers)?)
    }

    pub(super) fn forget_browser(&self, id: &str) -> Result<()> {
        if !id.starts_with("lan-") {
            return self.remove_device(id).map(|_| ());
        }
        self.lan.sessions.lock().retain(|_, s| s.device.id != id);
        self.engineers.lock().remove(id);
        Ok(())
    }

    fn start_operator(&self, peer: LanPeer) -> Result<String> {
        let mut sessions = self.lan.sessions.lock();
        if self.lan.snapshot.lock().epoch != peer.epoch {
            return Err(Error::new(
                ErrorCode::PermissionDenied,
                "The network changed.",
            ));
        }
        let now = now_ms();
        sessions.retain(|_, s| {
            if s.peer.epoch >= peer.epoch && s.device.paired_at + LIFETIME > now {
                return true;
            }
            self.engineers.lock().remove(&s.device.id);
            false
        });
        if sessions.len() >= LIMIT {
            return Err(Error::new(
                ErrorCode::Busy,
                "Too many LAN operator sessions.",
            ));
        }
        let token = format!("lan-{}", crate::store::random_hex(32)?);
        let device = PairedDevice {
            id: format!("lan-{}", crate::store::random_hex(16)?),
            name: format!("LAN {}", peer.ip),
            paired_at: now,
            last_seen: None,
            grants: Vec::new(),
        };
        sessions.insert(token.clone(), Session { device, peer });
        Ok(token)
    }
}

pub(super) async fn enter(
    State(shared): Ctx,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let door = &shared.door;
    let Some(client) = door.lan_peer(peer, &headers) else {
        return not_paired();
    };
    if !headers.contains_key(header::ORIGIN) {
        return cross_origin();
    }
    let mut response = json_response(StatusCode::OK, &Value::Null);
    if door.browser(peer, &headers).is_none() {
        let token = match door.start_operator(client) {
            Ok(token) => token,
            Err(e) => return refused(&e),
        };
        let value = format!("{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict");
        response
            .headers_mut()
            .insert(header::SET_COOKIE, HeaderValue::from_str(&value).unwrap());
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use if_addrs::{IfOperStatus, Ifv4Addr};

    impl Lan {
        fn permits(&self, peer: Ipv4Addr, headers: &HeaderMap, port: u16) -> bool {
            self.permits_with(peer, headers, port, || Ok(Vec::new()))
        }

        fn permits_with(
            &self,
            peer: Ipv4Addr,
            headers: &HeaderMap,
            port: u16,
            interfaces: impl FnOnce() -> std::io::Result<Vec<Interface>>,
        ) -> bool {
            self.peer_with(peer, headers, port, interfaces, |_| {
                panic!("fixed networks need no station")
            })
            .is_some()
        }
    }

    const DESKTOP: &str =
        r#"{"interface":"wlan0","network":"192.168.1.0","hostname":"deltax-pi5.local"}"#;

    fn nic(ip: &str, mask: &str) -> Interface {
        let netmask: Ipv4Addr = mask.parse().unwrap();
        Interface {
            name: "wlan0".into(),
            index: None,
            addr: IfAddr::V4(Ifv4Addr {
                ip: ip.parse().unwrap(),
                netmask,
                prefixlen: netmask.to_bits().count_ones() as u8,
                broadcast: None,
            }),
            oper_status: IfOperStatus::Up,
            is_p2p: false,
            #[cfg(windows)]
            adapter_name: String::new(),
        }
    }

    fn wifi_lan() -> Lan {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("lan-operator.json"),
            DESKTOP.replace("192.168.1.0", "wifi"),
        )
        .unwrap();
        assert!(Lan::load(dir.path(), true).network.is_none());
        Lan::load(dir.path(), false)
    }

    fn wifi_peer(
        lan: &Lan,
        client: &str,
        iface: &Interface,
        station: Option<u64>,
    ) -> Option<LanPeer> {
        let mut h = HeaderMap::new();
        h.insert(header::HOST, "deltax-pi5.local:8787".parse().unwrap());
        h.insert(
            header::ORIGIN,
            "http://deltax-pi5.local:8787".parse().unwrap(),
        );
        lan.peer_with(
            client.parse().unwrap(),
            &h,
            8787,
            || Ok(vec![iface.clone()]),
            |name| {
                assert_eq!(name, "wlan0");
                station
            },
        )
    }

    #[test]
    fn wifi_follows_the_live_netmask_on_hotspots_and_larger_networks() {
        let lan = wifi_lan();
        for (ip, mask, inside, outside) in [
            (
                "172.20.10.2",
                "255.255.255.240",
                "172.20.10.14",
                "172.20.10.16",
            ),
            ("10.31.16.1", "255.255.240.0", "10.31.19.255", "10.31.32.1"),
            ("100.64.1.2", "255.255.0.0", "100.64.9.0", "100.65.1.1"),
            (
                "203.0.113.18",
                "255.255.255.252",
                "203.0.113.17",
                "203.0.113.21",
            ),
        ] {
            let iface = nic(ip, mask);
            assert!(wifi_peer(&lan, inside, &iface, Some(1)).is_some());
            for peer in [ip, outside] {
                assert!(wifi_peer(&lan, peer, &iface, Some(1)).is_none());
            }
        }
        let iface = nic("172.20.10.2", "255.255.255.240");
        for peer in ["172.20.10.0", "172.20.10.15"] {
            assert!(wifi_peer(&lan, peer, &iface, Some(1)).is_none());
        }
        let mut h = HeaderMap::new();
        let check = |headers: &HeaderMap, list| {
            lan.peer_with(
                "172.20.10.1".parse().unwrap(),
                headers,
                8787,
                || Ok(list),
                |_| Some(1),
            )
        };
        h.insert(header::HOST, "172.20.10.2:8787".parse().unwrap());
        assert!(check(&h, vec![iface.clone()]).is_some());
        let alias = nic("172.20.10.3", "255.255.255.240");
        assert!(check(&h, vec![alias.clone()]).is_none());
        h.insert(header::HOST, "deltax-pi5.local:8787".parse().unwrap());
        assert!(check(&h, vec![iface, alias]).is_none());
    }

    #[test]
    fn wifi_requires_a_station_and_usable_unicast_network() {
        let lan = wifi_lan();
        let mut iface = nic("192.168.4.1", "255.255.255.0");
        assert!(wifi_peer(&lan, "192.168.4.2", &iface, None).is_none());
        iface.is_p2p = true;
        assert!(wifi_peer(&lan, "192.168.4.2", &iface, Some(1)).is_none());
        for mask in [
            "0.0.0.0",
            "255.0.255.0",
            "255.255.255.254",
            "255.255.255.255",
        ] {
            let iface = nic("192.168.4.1", mask);
            assert!(wifi_peer(&lan, "192.168.4.2", &iface, Some(1)).is_none());
        }
        for (ip, peer) in [
            ("0.0.0.1", "0.0.0.2"),
            ("127.0.0.1", "127.0.0.2"),
            ("169.254.2.1", "169.254.2.2"),
            ("224.0.0.1", "224.0.0.2"),
            ("240.0.0.1", "240.0.0.2"),
            ("192.168.4.0", "192.168.4.2"),
            ("192.168.4.255", "192.168.4.2"),
        ] {
            assert!(wifi_peer(&lan, peer, &nic(ip, "255.255.255.0"), Some(1)).is_none());
        }
    }

    #[test]
    fn wifi_switch_during_address_lookup_fails_closed() {
        let lan = wifi_lan();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "deltax-pi5.local:8787".parse().unwrap());
        let generation = std::cell::Cell::new(Some(1));
        let peer = lan.peer_with(
            "10.0.0.10".parse().unwrap(),
            &headers,
            8787,
            || {
                generation.set(None);
                Ok(vec![nic("10.0.0.2", "255.255.255.0")])
            },
            |_| generation.get(),
        );
        assert!(peer.is_none());
    }

    #[test]
    fn wifi_switch_revokes_cookies_and_streams_even_when_addresses_repeat() {
        let lan = wifi_lan();
        let iface = nic("10.1.2.3", "255.255.255.0");
        let ip = "10.1.2.4";
        let old = wifi_peer(&lan, ip, &iface, Some(1)).unwrap();
        lan.sessions.lock().insert(
            "lan-old".into(),
            Session {
                peer: old,
                device: PairedDevice {
                    id: "lan-browser".into(),
                    name: "Mock".into(),
                    paired_at: now_ms(),
                    last_seen: None,
                    grants: vec![],
                },
            },
        );
        assert!(lan.session("lan-old", old).is_some());
        let other = wifi_peer(&lan, "10.1.2.5", &iface, Some(1)).unwrap();
        assert!(lan.session("lan-old", other).is_none());
        let active = |generation| {
            lan.active_with(
                "lan-browser",
                || Ok(vec![iface.clone()]),
                |_| Some(generation),
            )
        };
        assert!(active(1));
        lan.snapshot.lock().checked = None;
        assert!(!active(2));
        assert!(lan.session("lan-old", old).is_none());

        let mut previous = old;
        for changed in [
            iface.clone(),
            nic("10.1.2.6", "255.255.255.0"),
            nic("10.1.2.6", "255.255.255.240"),
        ] {
            let new = wifi_peer(&lan, ip, &changed, Some(2)).unwrap();
            assert_ne!(previous.epoch, new.epoch);
            assert!(lan.session("lan-old", new).is_none());
            assert!(!active(2));
            previous = new;
        }
        let before = wifi_peer(&lan, ip, &iface, Some(1)).unwrap();
        assert!(wifi_peer(&lan, ip, &iface, None).is_none());
        let recovered = wifi_peer(&lan, ip, &iface, Some(1)).unwrap();
        assert_ne!(before.epoch, recovered.epoch);
        assert!(lan.session("lan-old", recovered).is_none());
        assert!(!active(1));
    }

    #[test]
    fn desktop_requires_explicit_private_network_and_local_name() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("lan-operator.json");
        assert!(Lan::load(dir.path(), false).network.is_none());
        for invalid in [
            DESKTOP.replace("wlan0", ""),
            DESKTOP.replace("192.168.1.0", "192.168.1.33"),
            DESKTOP.replace("192.168.1.0", "8.8.8.0"),
            DESKTOP.replace(".local", ".example"),
            DESKTOP.replace("deltax-pi5", "x.y"),
            DESKTOP.replace("deltax-pi5", "*"),
            DESKTOP.replace('}', r#","other":true}"#),
        ] {
            std::fs::write(&config, invalid).unwrap();
            assert!(Lan::load(dir.path(), false).network.is_none());
        }
        std::fs::write(config, DESKTOP).unwrap();
        assert!(Lan::load(dir.path(), true).network.is_none());
    }

    #[test]
    fn desktop_checks_live_network_host_origin_and_peer_on_each_request() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("lan-operator.json"), DESKTOP).unwrap();
        let lan = Lan::load(dir.path(), false);
        let peer = Ipv4Addr::new(192, 168, 1, 7);
        let mut iface = nic("192.168.1.33", "255.255.255.0");
        let mut h = HeaderMap::new();
        let allows = |headers: &HeaderMap, nic: &Interface| {
            lan.permits_with(peer, headers, 8787, || Ok(vec![nic.clone()]))
        };
        for host in ["192.168.1.33:8787", "deltax-pi5.local:8787"] {
            h.insert(header::HOST, host.parse().unwrap());
            assert!(allows(&h, &iface));
        }
        assert!(!lan.permits_with(peer, &h, 8787, || Ok(vec![])));
        assert!(!lan.permits_with(peer, &h, 8787, || Err(std::io::ErrorKind::Other.into())));
        let foreign = Ipv4Addr::new(192, 168, 4, 10);
        assert!(!lan.permits_with(foreign, &h, 8787, || Ok(vec![iface.clone()])));
        for host in [
            "other.local:8787",
            "192.168.1.34:8787",
            "deltax-pi5.local:8788",
        ] {
            h.insert(header::HOST, host.parse().unwrap());
            assert!(!allows(&h, &iface));
        }
        h.insert(header::HOST, "deltax-pi5.local:8787".parse().unwrap());
        h.insert(header::ORIGIN, "http://other.local:8787".parse().unwrap());
        assert!(!allows(&h, &iface));
        h.insert(
            header::ORIGIN,
            "http://deltax-pi5.local:8787".parse().unwrap(),
        );
        assert!(allows(&h, &iface));
        for name in [
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-host",
            "x-real-ip",
        ] {
            h.insert(name, "192.168.1.33".parse().unwrap());
            assert!(!allows(&h, &iface));
            h.remove(name);
        }
        iface.name = "eth0".into();
        assert!(!allows(&h, &iface));
        iface.name = "wlan0".into();
        iface.oper_status = IfOperStatus::Down;
        assert!(!allows(&h, &iface));
        iface.oper_status = IfOperStatus::Up;
        if let IfAddr::V4(addr) = &mut iface.addr {
            addr.netmask = Ipv4Addr::new(255, 255, 0, 0);
        }
        assert!(!allows(&h, &iface));
        if let IfAddr::V4(addr) = &mut iface.addr {
            addr.netmask = Ipv4Addr::new(255, 255, 255, 0);
            addr.ip = Ipv4Addr::new(192, 168, 4, 1);
        }
        assert!(!allows(&h, &iface));
    }

    #[test]
    fn direct_operator_requires_the_configured_host_and_real_peer() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("lan-operator.json");
        let mut h = HeaderMap::new();
        h.insert(header::HOST, HeaderValue::from_static("192.168.1.36:8787"));
        let peer = Ipv4Addr::new(192, 168, 1, 3);
        for bad in ["", "invalid", r#""8.8.8.8""#] {
            std::fs::write(&config, bad).unwrap();
            assert!(!Lan::load(dir.path(), true).permits(peer, &h, 8787));
        }
        std::fs::write(&config, r#""192.168.1.36""#).unwrap();
        assert!(!Lan::load(dir.path(), false).permits(peer, &h, 8787));
        let lan = Lan::load(dir.path(), true);
        assert!(lan.permits(peer, &h, 8787));
        assert!(!lan.permits(Ipv4Addr::new(192, 168, 2, 3), &h, 8787));
        assert!(!lan.permits(peer, &h, 8888));
        h.insert("x-forwarded-for", HeaderValue::from_static("192.168.1.3"));
        assert!(!lan.permits(peer, &h, 8787));
        h.remove("x-forwarded-for");
        h.insert(header::HOST, HeaderValue::from_static("other.example:8787"));
        assert!(!lan.permits(peer, &h, 8787));
    }
}
