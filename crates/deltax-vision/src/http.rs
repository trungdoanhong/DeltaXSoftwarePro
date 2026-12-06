//! Just enough HTTP/1.1 to talk to an external detector: one request per connection, plain
//! `http://` (a detector runs on this computer or on the local network), answers with a
//! `Content-Length`, chunked, or ended by closing the connection. No dependency: the whole
//! exchange is a few hundred bytes plus one JPEG.

use std::fmt;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Answers larger than this are refused (a detector answers with a list of boxes).
const MAX_BODY: usize = 16 * 1024 * 1024;
const MAX_HEAD: usize = 64 * 1024;

/// Where a detector answers: `http://host:port/path`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    /// The path before the detector's own (`/yolo` in `http://pc:8000/yolo`), without the
    /// last `/`; empty for the root.
    pub base: String,
}

impl Url {
    /// `http://host[:port][/path]`; the port defaults to 80. `https` is refused (a detector
    /// is on this computer or the local network), so is anything else.
    pub fn parse(text: &str) -> Result<Url, String> {
        let text = text.trim();
        let lower = text.to_ascii_lowercase();
        if lower.starts_with("https://") {
            return Err(format!(
                "\"{text}\": https is not supported; a detector answers over plain http on this computer or the local network"
            ));
        }
        let rest = if lower.starts_with("http://") {
            &text[7..]
        } else if lower.contains("://") {
            return Err(format!("\"{text}\" is not an http address"));
        } else {
            text
        };
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, ""),
        };
        if path.contains(['?', '#', ' ']) {
            return Err(format!(
                "\"{text}\": the address cannot have a query or spaces"
            ));
        }
        let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
            // [::1]:8000
            let end = inner
                .find(']')
                .ok_or_else(|| format!("\"{text}\" is not a valid address"))?;
            let port = inner[end + 1..].strip_prefix(':');
            (&inner[..end], port)
        } else {
            match authority.rsplit_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            }
        };
        if host.is_empty() || host.contains(['@', ' ', '/']) {
            return Err(format!("\"{text}\" has no valid host"));
        }
        let port =
            match port {
                None => 80,
                Some(port) => port.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| {
                    format!("\"{text}\": the port must be a number from 1 to 65535")
                })?,
            };
        Ok(Url {
            host: host.to_string(),
            port,
            base: path.trim_end_matches('/').to_string(),
        })
    }

    /// The detector runs on this computer.
    pub fn is_local(&self) -> bool {
        matches!(
            self.host.to_ascii_lowercase().as_str(),
            "127.0.0.1" | "localhost" | "::1"
        )
    }
}

impl fmt::Display for Url {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "http://[{}]:{}{}", self.host, self.port, self.base)
        } else {
            write!(f, "http://{}:{}{}", self.host, self.port, self.base)
        }
    }
}

/// Why a request went wrong.
#[derive(Debug)]
pub enum Failure {
    /// Nothing answers at the address (refused, unreachable): the detector does not run.
    Connect(String),
    /// No (complete) answer within the time.
    Timeout,
    /// Something took the connection but did not answer in HTTP the way this client reads
    /// it (or closed the connection first).
    Protocol(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Failure::Connect(why) => write!(f, "{why}"),
            Failure::Timeout => write!(f, "no answer in time"),
            Failure::Protocol(why) => write!(f, "{why}"),
        }
    }
}

pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Percent-encode a query value.
pub fn encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `GET` (no body) or `POST` (`body` with its content type) `path_and_query` at `url`,
/// all of it within `timeout`.
pub fn request(
    url: &Url,
    method: &str,
    path_and_query: &str,
    body: Option<(&str, &[u8])>,
    timeout: Duration,
) -> Result<Response, Failure> {
    let deadline = Instant::now() + timeout;
    let left = || deadline.saturating_duration_since(Instant::now());
    let addresses: Vec<_> = (url.host.as_str(), url.port)
        .to_socket_addrs()
        .map_err(|e| Failure::Connect(format!("the host {} is not known ({e})", url.host)))?
        .collect();
    let mut stream = None;
    let mut last = String::from("no address");
    for address in addresses {
        let wait = left();
        if wait.is_zero() {
            return Err(Failure::Timeout);
        }
        match TcpStream::connect_timeout(&address, wait) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => last = "timed out".into(),
            Err(e) => last = e.to_string(),
        }
    }
    let Some(mut stream) = stream else {
        return Err(if last == "timed out" {
            Failure::Timeout
        } else {
            Failure::Connect(format!("nothing answers at {url} ({last})"))
        });
    };
    let _ = stream.set_nodelay(true);
    // Connected: something listens there, so a broken connection is the detector's doing (it
    // closed it, or crashed while answering), not "nothing answers".
    let io = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => Failure::Timeout,
        _ => Failure::Protocol(format!("it closed the connection before answering ({e})")),
    };
    let host = if url.host.contains(':') {
        format!("[{}]:{}", url.host, url.port)
    } else {
        format!("{}:{}", url.host, url.port)
    };
    let mut head = format!(
        "{method} {}{path_and_query} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: DeltaXSoftwarePro\r\nAccept: application/json\r\nConnection: close\r\n",
        url.base
    );
    match body {
        Some((kind, bytes)) => {
            head.push_str(&format!(
                "Content-Type: {kind}\r\nContent-Length: {}\r\n\r\n",
                bytes.len()
            ));
        }
        None => head.push_str("\r\n"),
    }
    stream
        .set_write_timeout(Some(left().max(Duration::from_millis(1))))
        .map_err(io)?;
    stream.write_all(head.as_bytes()).map_err(io)?;
    if let Some((_, bytes)) = body {
        stream.write_all(bytes).map_err(io)?;
    }
    stream.flush().map_err(io)?;
    // Read until the head is complete, then as much of the body as it says.
    let mut data = Vec::with_capacity(4096);
    let mut chunk = [0u8; 16 * 1024];
    let head_end = loop {
        if let Some(at) = find(&data, b"\r\n\r\n") {
            break at + 4;
        }
        if data.len() > MAX_HEAD {
            return Err(Failure::Protocol("the answer's head is too long".into()));
        }
        let n = read_some(&mut stream, &mut chunk, left()).map_err(io)?;
        if n == 0 {
            return Err(Failure::Protocol(if data.is_empty() {
                format!("{url} closed the connection without an answer")
            } else {
                "the answer ended in its head".into()
            }));
        }
        data.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&data[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|_| status_line.starts_with("HTTP/"))
        .ok_or_else(|| Failure::Protocol(format!("{url} did not answer in HTTP")))?;
    let mut length = None;
    let mut chunked = false;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        if name == "content-length" {
            length = Some(
                value
                    .parse::<usize>()
                    .map_err(|_| Failure::Protocol("bad Content-Length".into()))?,
            );
        } else if name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked") {
            chunked = true;
        }
    }
    if length.is_some_and(|n| n > MAX_BODY) {
        return Err(Failure::Protocol("the answer is too large".into()));
    }
    let mut rest = data[head_end..].to_vec();
    let mut ended = false;
    let mut more = |rest: &mut Vec<u8>, ended: &mut bool| -> Result<(), Failure> {
        if *ended {
            return Err(Failure::Protocol("the answer ended too early".into()));
        }
        let n = read_some(&mut stream, &mut chunk, left()).map_err(io)?;
        if n == 0 {
            *ended = true;
        }
        rest.extend_from_slice(&chunk[..n]);
        if rest.len() > MAX_BODY + 64 * 1024 {
            return Err(Failure::Protocol("the answer is too large".into()));
        }
        Ok(())
    };
    let body = if chunked {
        let mut body = Vec::new();
        let mut at = 0;
        loop {
            let line_end = loop {
                if let Some(end) = find(&rest[at..], b"\r\n") {
                    break at + end;
                }
                more(&mut rest, &mut ended)?;
            };
            let size_text = String::from_utf8_lossy(&rest[at..line_end]).to_string();
            let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
                .map_err(|_| Failure::Protocol("bad chunk size".into()))?;
            at = line_end + 2;
            if size == 0 {
                break body;
            }
            if body.len() + size > MAX_BODY {
                return Err(Failure::Protocol("the answer is too large".into()));
            }
            while rest.len() < at + size + 2 {
                more(&mut rest, &mut ended)?;
            }
            body.extend_from_slice(&rest[at..at + size]);
            at += size + 2;
        }
    } else if let Some(length) = length {
        while rest.len() < length {
            more(&mut rest, &mut ended)?;
        }
        rest.truncate(length);
        rest
    } else {
        // Until the connection closes.
        while !ended {
            more(&mut rest, &mut ended)?;
        }
        rest
    };
    Ok(Response { status, body })
}

fn read_some(stream: &mut TcpStream, into: &mut [u8], left: Duration) -> std::io::Result<usize> {
    if left.is_zero() {
        return Err(std::io::ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(left))?;
    loop {
        match stream.read(into) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            other => return other,
        }
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn addresses_are_read_and_written_back() {
        let url = Url::parse("http://192.168.1.50:8000/yolo/").unwrap();
        assert_eq!(
            (url.host.as_str(), url.port, url.base.as_str()),
            ("192.168.1.50", 8000, "/yolo")
        );
        assert_eq!(url.to_string(), "http://192.168.1.50:8000/yolo");
        assert!(!url.is_local());
        let plain = Url::parse("localhost:8765").unwrap();
        assert_eq!(plain.to_string(), "http://localhost:8765");
        assert!(plain.is_local());
        assert_eq!(Url::parse("HTTP://pc").unwrap().port, 80);
        assert_eq!(
            Url::parse("http://[::1]:9000").unwrap().to_string(),
            "http://[::1]:9000"
        );
        for bad in [
            "https://pc:8000",
            "ftp://pc",
            "http://:8000",
            "http://pc:0",
            "http://pc:99999",
            "http://pc:80/detect?x=1",
            "",
        ] {
            assert!(Url::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn query_values_are_encoded() {
        assert_eq!(encode("Job 1/ä"), "Job%201%2F%C3%A4");
    }

    /// A server that answers one request with `answer` and hands back what it was sent.
    fn serve_once(answer: &'static [u8]) -> (Url, std::thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 4096];
            // Read the head and the body it announces.
            loop {
                let n = stream.read(&mut buf).unwrap();
                got.extend_from_slice(&buf[..n]);
                if let Some(at) = find(&got, b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&got[..at]).to_lowercase();
                    let length = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map(|v| v.trim().parse::<usize>().unwrap())
                        .unwrap_or(0);
                    if got.len() >= at + 4 + length {
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
            stream.write_all(answer).unwrap();
            got
        });
        (
            Url::parse(&format!("http://127.0.0.1:{port}/base")).unwrap(),
            handle,
        )
    }

    #[test]
    fn a_post_sends_its_body_and_reads_a_sized_answer() {
        let (url, server) =
            serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n{\"objects\":[]}extra");
        let answer = request(
            &url,
            "POST",
            "/detect?job=A",
            Some(("image/jpeg", b"JPEG")),
            Duration::from_secs(2),
        )
        .unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(answer.body, b"{\"objects\":[]");
        let sent = String::from_utf8(server.join().unwrap()).unwrap();
        assert!(
            sent.starts_with("POST /base/detect?job=A HTTP/1.1\r\n"),
            "{sent}"
        );
        assert!(sent.contains("Content-Type: image/jpeg\r\n"));
        assert!(sent.ends_with("\r\n\r\nJPEG"));
    }

    #[test]
    fn chunked_answers_and_answers_ended_by_closing_are_read() {
        let (url, _server) = serve_once(
            b"HTTP/1.1 500 Internal Server Error\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"er\r\n9\r\nror\":\"x\"}\r\n0\r\n\r\n",
        );
        let answer = request(&url, "GET", "/info", None, Duration::from_secs(2)).unwrap();
        assert_eq!(answer.status, 500);
        assert_eq!(answer.body, b"{\"error\":\"x\"}");
        let (url, _server) = serve_once(b"HTTP/1.0 200 OK\r\n\r\n{\"name\":\"n\"}");
        let answer = request(&url, "GET", "/info", None, Duration::from_secs(2)).unwrap();
        assert_eq!(answer.body, b"{\"name\":\"n\"}");
    }

    #[test]
    fn nothing_listening_and_no_answer_in_time_are_told_apart() {
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let url = Url::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        // Windows tries a closed port again for a while: a short wait may run out first.
        assert!(matches!(
            request(&url, "GET", "/info", None, Duration::from_secs(3)),
            Err(Failure::Connect(_) | Failure::Timeout)
        ));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!(
            "http://127.0.0.1:{}",
            listener.local_addr().unwrap().port()
        ))
        .unwrap();
        let started = Instant::now();
        assert!(matches!(
            request(&url, "GET", "/info", None, Duration::from_millis(300)),
            Err(Failure::Timeout)
        ));
        assert!(started.elapsed() < Duration::from_secs(2));
        drop(listener);
    }
}
