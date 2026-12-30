//! Optional direct Operator access on one trusted IPv4 /24.
//! Sessions live in memory and never become paired devices or inherit pendant grants.
use super::*;

const LIFETIME: u64 = 12 * 60 * 60 * 1000;
const LIMIT: usize = 128;

struct Session {
    device: PairedDevice,
    peer: Ipv4Addr,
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
    network: Ipv4Addr,
    hostname: String,
}

impl DesktopNetwork {
    fn valid(&self) -> bool {
        self.network.is_private()
            && self.network.octets()[3] == 0
            && !self.interface.trim().is_empty()
            && self.hostname.strip_suffix(".local").is_some_and(|name| {
                (1..=63).contains(&name.len())
                    && !name.starts_with('-')
                    && !name.ends_with('-')
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    }

    fn contains(&self, ip: Ipv4Addr) -> bool {
        self.network.octets()[..3] == ip.octets()[..3] && !matches!(ip.octets()[3], 0 | 255)
    }

    fn matches(&self, iface: &if_addrs::Interface) -> bool {
        iface.name == self.interface
            && iface.is_oper_up()
            && !iface.is_p2p()
            && matches!(&iface.addr, if_addrs::IfAddr::V4(v4)
                if v4.netmask == Ipv4Addr::new(255, 255, 255, 0) && self.contains(v4.ip))
    }
}

#[derive(Default)]
pub(super) struct Lan {
    network: Option<Network>,
    sessions: Mutex<HashMap<String, Session>>,
    stream_checked: Mutex<Option<std::time::Instant>>,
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

    fn permits(&self, peer: Ipv4Addr, headers: &HeaderMap, port: u16) -> bool {
        self.permits_with(peer, headers, port, if_addrs::get_if_addrs)
    }

    fn permits_with(
        &self,
        peer: Ipv4Addr,
        headers: &HeaderMap,
        port: u16,
        interfaces: impl FnOnce() -> std::io::Result<Vec<if_addrs::Interface>>,
    ) -> bool {
        let Some(host) = headers.get(header::HOST) else {
            return false;
        };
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
            return false;
        }
        match &self.network {
            Some(Network::Headless(ip)) => {
                ip.octets()[..3] == peer.octets()[..3] && host == format!("{ip}:{port}").as_str()
            }
            Some(Network::Desktop(net)) => {
                net.contains(peer)
                    && interfaces().is_ok_and(|list| {
                        list.iter().any(|iface| {
                            net.matches(iface)
                                && (host == format!("{}:{port}", iface.ip()).as_str()
                                    || host == format!("{}:{port}", net.hostname).as_str())
                        })
                    })
            }
            None => false,
        }
    }

    pub fn active(&self, id: &str) -> bool {
        let now = now_ms();
        let active = self
            .sessions
            .lock()
            .values()
            .any(|s| s.device.id == id && s.device.paired_at + LIFETIME > now);
        let Some(Network::Desktop(net)) = &self.network else {
            return active;
        };
        if !active {
            return false;
        }
        // Only established event streams share a brief check. Every HTTP
        // request (including every command) checks the live interface above.
        let mut last = self.stream_checked.lock();
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return true;
        }
        let up =
            if_addrs::get_if_addrs().is_ok_and(|list| list.iter().any(|iface| net.matches(iface)));
        *last = up.then(std::time::Instant::now);
        up
    }
}

impl Door {
    pub(super) fn lan_peer(&self, peer: SocketAddr, headers: &HeaderMap) -> Option<Ipv4Addr> {
        let SocketAddr::V4(peer) = peer else {
            return None;
        };
        let ip = *peer.ip();
        let port = (*self.listening.lock())?;
        self.lan.permits(ip, headers, port).then_some(ip)
    }

    pub(super) fn browser(&self, peer: SocketAddr, headers: &HeaderMap) -> Option<PairedDevice> {
        let token = cookie_token(headers)?;
        if !token.starts_with("lan-") {
            return self.store.device_for(token);
        }
        let peer = self.lan_peer(peer, headers)?;
        let sessions = self.lan.sessions.lock();
        let s = sessions.get(token)?;
        (s.peer == peer && s.device.paired_at + LIFETIME > now_ms()).then(|| s.device.clone())
    }

    pub(super) fn forget_browser(&self, id: &str) -> Result<()> {
        if !id.starts_with("lan-") {
            return self.remove_device(id).map(|_| ());
        }
        self.lan.sessions.lock().retain(|_, s| s.device.id != id);
        self.engineers.lock().remove(id);
        Ok(())
    }

    fn start_operator(&self, peer: Ipv4Addr) -> Result<String> {
        let mut sessions = self.lan.sessions.lock();
        let now = now_ms();
        sessions.retain(|_, s| {
            if s.device.paired_at + LIFETIME > now {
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
            name: format!("LAN {peer}"),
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
    let Some(ip) = door.lan_peer(peer, &headers) else {
        return not_paired();
    };
    if !headers.contains_key(header::ORIGIN) {
        return cross_origin();
    }
    let mut response = json_response(StatusCode::OK, &Value::Null);
    if door.browser(peer, &headers).is_none() {
        let token = match door.start_operator(ip) {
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
    use if_addrs::{IfAddr, IfOperStatus, Ifv4Addr, Interface};

    const DESKTOP: &str =
        r#"{"interface":"wlan0","network":"192.168.1.0","hostname":"deltax-pi5.local"}"#;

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
        let mut iface = Interface {
            name: "wlan0".into(),
            index: None,
            addr: IfAddr::V4(Ifv4Addr {
                ip: Ipv4Addr::new(192, 168, 1, 33),
                netmask: Ipv4Addr::new(255, 255, 255, 0),
                prefixlen: 24,
                broadcast: None,
            }),
            oper_status: IfOperStatus::Up,
            is_p2p: false,
            #[cfg(windows)]
            adapter_name: String::new(),
        };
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
