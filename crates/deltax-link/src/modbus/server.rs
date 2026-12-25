//! A Modbus TCP server: answers from a [`Bank`] of bits and registers. The app's PLC door
//! and the PLC of the tests are both one of these.

use super::codec::{tcp_frame, tcp_header, Exception, Request, Response, MBAP_LEN};
use deltax_contract::{Error, ErrorCode, Result};
use parking_lot::Mutex;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// The data a server answers from. Called on the server's tasks: answer at once.
pub trait Bank: Send + Sync {
    /// `coils`: the coils (read and written), else the discrete inputs.
    fn read_bits(&self, coils: bool, address: u16, count: u16) -> BankResult<Vec<bool>>;
    /// `holding`: the holding registers (read and written), else the input registers.
    fn read_words(&self, holding: bool, address: u16, count: u16) -> BankResult<Vec<u16>>;
    fn write_bits(&self, address: u16, values: &[bool]) -> BankResult<()>;
    fn write_words(&self, address: u16, values: &[u16]) -> BankResult<()>;
}

pub type BankResult<T> = std::result::Result<T, Exception>;

/// What `bank` answers to `request`.
pub fn answer(bank: &dyn Bank, request: &Request) -> BankResult<Response> {
    Ok(match request {
        Request::ReadCoils { address, count } => {
            Response::Bits(bank.read_bits(true, *address, *count)?)
        }
        Request::ReadDiscreteInputs { address, count } => {
            Response::Bits(bank.read_bits(false, *address, *count)?)
        }
        Request::ReadHoldingRegisters { address, count } => {
            Response::Words(bank.read_words(true, *address, *count)?)
        }
        Request::ReadInputRegisters { address, count } => {
            Response::Words(bank.read_words(false, *address, *count)?)
        }
        Request::WriteCoil { address, on } => {
            bank.write_bits(*address, &[*on])?;
            Response::Written
        }
        Request::WriteRegister { address, value } => {
            bank.write_words(*address, &[*value])?;
            Response::Written
        }
        Request::WriteCoils { address, values } => {
            bank.write_bits(*address, values)?;
            Response::Written
        }
        Request::WriteRegisters { address, values } => {
            bank.write_words(*address, values)?;
            Response::Written
        }
    })
}

/// Clients served at once. A cell has one PLC, perhaps a panel next to it.
const MAX_CLIENTS: usize = 8;
/// A client that sends nothing for this long is dropped (a PLC polls all the time).
const IDLE_LIMIT: Duration = Duration::from_secs(120);

/// Called with the addresses of the connected clients whenever one comes or goes.
pub type ClientsChanged = Arc<dyn Fn(&[String]) + Send + Sync>;

#[derive(Clone, Default)]
pub struct ServerOptions {
    /// Only this address may connect.
    pub only_from: Option<IpAddr>,
    pub on_clients: Option<ClientsChanged>,
}

/// A running Modbus TCP server. Stops, and drops its clients, when dropped.
pub struct ModbusServer {
    port: u16,
    stop: watch::Sender<bool>,
    clients: Arc<Mutex<Vec<String>>>,
}

impl ModbusServer {
    /// Listen on `port` of every network of this computer (`0`: any free port).
    pub async fn bind(port: u16, bank: Arc<dyn Bank>, options: ServerOptions) -> Result<Self> {
        let listener = TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
            .await
            .map_err(|e| bind_error(&e, port))?;
        let port = listener
            .local_addr()
            .map_err(|e| Error::new(ErrorCode::Io, format!("no local address: {e}")))?
            .port();
        let (stop, stopped) = watch::channel(false);
        let clients = Arc::new(Mutex::new(Vec::new()));
        tokio::spawn(accept_loop(
            listener,
            bank,
            options,
            clients.clone(),
            stopped,
        ));
        Ok(Self {
            port,
            stop,
            clients,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Addresses of the clients connected now.
    pub fn clients(&self) -> Vec<String> {
        self.clients.lock().clone()
    }
}

impl Drop for ModbusServer {
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}

fn bind_error(e: &std::io::Error, port: u16) -> Error {
    match e.kind() {
        std::io::ErrorKind::AddrInUse => Error::new(
            ErrorCode::PortBusy,
            format!("port {port} is already used by another program"),
        ),
        std::io::ErrorKind::PermissionDenied => Error::new(
            ErrorCode::SystemDenied,
            format!("this computer does not let the app listen on port {port}: ports under 1024 need administrator rights; choose another port (1502)"),
        ),
        _ => Error::new(ErrorCode::Io, format!("cannot listen on port {port}: {e}")),
    }
}

async fn stop_requested(stopped: &mut watch::Receiver<bool>) {
    // The sender is gone with the server: that is a stop too.
    let _ = stopped.wait_for(|stop| *stop).await;
}

async fn accept_loop(
    listener: TcpListener,
    bank: Arc<dyn Bank>,
    options: ServerOptions,
    clients: Arc<Mutex<Vec<String>>>,
    mut stopped: watch::Receiver<bool>,
) {
    loop {
        let accepted = tokio::select! {
            biased;
            _ = stop_requested(&mut stopped) => return,
            accepted = listener.accept() => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(pair) => pair,
            Err(e) => {
                tracing::debug!("Modbus server: accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let allowed = options
            .only_from
            .is_none_or(|only| same_address(only, peer.ip()));
        if !allowed || clients.lock().len() >= MAX_CLIENTS {
            tracing::info!(%peer, allowed, "Modbus server: connection refused");
            continue;
        }
        let name = peer.to_string();
        set_clients(&clients, &options, |list| list.push(name.clone()));
        let (bank, options, clients, stopped) = (
            bank.clone(),
            options.clone(),
            clients.clone(),
            stopped.clone(),
        );
        tokio::spawn(async move {
            serve_client(stream, bank, stopped).await;
            set_clients(&clients, &options, |list| {
                if let Some(index) = list.iter().position(|c| *c == name) {
                    list.remove(index);
                }
            });
        });
    }
}

/// An IPv4 address is the same as its IPv6-mapped form.
fn same_address(a: IpAddr, b: IpAddr) -> bool {
    a.to_canonical() == b.to_canonical()
}

fn set_clients(
    clients: &Mutex<Vec<String>>,
    options: &ServerOptions,
    change: impl FnOnce(&mut Vec<String>),
) {
    let now = {
        let mut list = clients.lock();
        change(&mut list);
        list.clone()
    };
    if let Some(told) = &options.on_clients {
        told(&now);
    }
}

async fn serve_client(
    mut stream: TcpStream,
    bank: Arc<dyn Bank>,
    mut stopped: watch::Receiver<bool>,
) {
    let _ = stream.set_nodelay(true);
    loop {
        let mut header = [0u8; MBAP_LEN];
        let read = tokio::select! {
            biased;
            _ = stop_requested(&mut stopped) => return,
            read = tokio::time::timeout(IDLE_LIMIT, stream.read_exact(&mut header)) => read,
        };
        if !matches!(read, Ok(Ok(_))) {
            return;
        }
        let Some((transaction, unit, len)) = tcp_header(&header) else {
            return;
        };
        let mut pdu = vec![0u8; len];
        match tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut pdu)).await {
            Ok(Ok(_)) => {}
            _ => return,
        }
        let reply = match Request::decode(&pdu) {
            Ok(request) => match answer(bank.as_ref(), &request) {
                Ok(response) => response.encode(&request),
                Err(exception) => exception.encode(request.function()),
            },
            Err(exception) => exception.encode(pdu[0]),
        };
        if stream
            .write_all(&tcp_frame(transaction, unit, &reply))
            .await
            .is_err()
        {
            return;
        }
    }
}
