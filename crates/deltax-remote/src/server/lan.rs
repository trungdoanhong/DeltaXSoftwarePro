//! Optional direct Operator access on one trusted IPv4 /24. Only for headless installations.
//! Sessions live in memory and never become paired devices or inherit pendant grants.
use super::*;

const LIFETIME: u64 = 12 * 60 * 60 * 1000;
const LIMIT: usize = 128;

struct Session {
    device: PairedDevice,
    peer: Ipv4Addr,
}

#[derive(Default)]
pub(super) struct Lan {
    host: Option<Ipv4Addr>,
    sessions: Mutex<HashMap<String, Session>>,
}

impl Lan {
    pub fn load(data: &std::path::Path, headless: bool) -> Self {
        let mut lan = Self::default();
        if headless {
            lan.host = std::fs::read(data.join("lan-operator.json"))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Ipv4Addr>(&bytes).ok())
                .filter(|ip| ip.is_private() || ip.is_loopback());
        }
        lan
    }

    fn permits(&self, peer: Ipv4Addr, headers: &HeaderMap, port: u16) -> bool {
        let Some(host) = self.host else { return false };
        host.octets()[..3] == peer.octets()[..3]
            && (port != 0
                && headers
                    .get(header::HOST)
                    .is_some_and(|h| h == format!("{host}:{port}").as_str()))
            && ![
                "forwarded",
                "x-forwarded-for",
                "x-forwarded-host",
                "x-real-ip",
            ]
            .iter()
            .any(|name| headers.contains_key(*name))
            && same_origin(headers)
    }

    pub fn active(&self, id: &str) -> bool {
        let now = now_ms();
        self.sessions
            .lock()
            .values()
            .any(|s| s.device.id == id && s.device.paired_at + LIFETIME > now)
    }
}

impl Door {
    pub(super) fn lan_peer(&self, peer: SocketAddr, headers: &HeaderMap) -> Option<Ipv4Addr> {
        let SocketAddr::V4(peer) = peer else {
            return None;
        };
        let ip = *peer.ip();
        self.lan
            .permits(ip, headers, (*self.listening.lock())?)
            .then_some(ip)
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
