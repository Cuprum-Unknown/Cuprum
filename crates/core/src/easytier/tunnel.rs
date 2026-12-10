//! EasyTier tunnel lifecycle, host discovery and loopback forwarding readiness.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::easytier::argument::{Argument, PortForward, Proto};
use crate::easytier::process::{EasyTierProcess, LaunchConfig, ProcessError, spawn};
use crate::easytier::status::{EasyTierMember, parse_peers};
use crate::logs::Logs;
use crate::room::{HostCandidate, RoomCode, discover_host, host_hostname};

pub const DEFAULT_RELAYS: [&str; 4] = [
    "tcp://public.easytier.top:11010",
    "tcp://public2.easytier.cn:54321",
    "https://etnode.zkitefly.eu.org/node1",
    "https://etnode.zkitefly.eu.org/node2",
];

const HOST_ADDRESS: Ipv4Addr = Ipv4Addr::new(10, 144, 144, 1);
const STATUS_MESSAGE: &str = "cannot parse the EasyTier peer list";
const CORE_EXITED: &str = "The EasyTier core exited. Open the log for the reason.";
const READY_TIMEOUT: Duration = Duration::from_secs(6);
const STARTUP_RETRY: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Host,
    Guest,
}

pub struct TunnelConfig {
    pub core: PathBuf,
    pub cli: PathBuf,
    pub room: RoomCode,
    pub role: Role,
    pub port: u16,
    pub relays: Vec<String>,
}

#[derive(Debug)]
pub enum TunnelError {
    Process(ProcessError),
    Status(String),
    Io { path: PathBuf, source: io::Error },
}

impl std::fmt::Display for TunnelError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Process(error) => write!(formatter, "{error}"),
            Self::Status(message) => formatter.write_str(message),
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for TunnelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Process(error) => Some(error),
            Self::Status(_) => None,
            Self::Io { source, .. } => Some(source),
        }
    }
}

impl From<ProcessError> for TunnelError {
    fn from(error: ProcessError) -> Self {
        Self::Process(error)
    }
}

pub(crate) fn host_arguments(room: &RoomCode, relays: &[String], port: u16) -> Vec<Argument> {
    let mut arguments = base_arguments(room, relays);
    arguments.push(Argument::HostName(host_hostname(port).into()));
    arguments.push(Argument::IPv4(HOST_ADDRESS));
    arguments.push(Argument::TcpWhitelist(port));
    arguments.push(Argument::UdpWhitelist(port));
    arguments
}

pub(crate) fn guest_arguments(
    room: &RoomCode,
    relays: &[String],
    port: u16,
    forward: Option<SocketAddr>,
) -> Vec<Argument> {
    let mut arguments = base_arguments(room, relays);
    arguments.push(Argument::DHCP);
    arguments.push(Argument::NoTun);
    if let Some(host) = forward {
        for proto in [Proto::TCP, Proto::UDP] {
            arguments.push(Argument::PortForward(PortForward {
                local: SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
                remote: host,
                proto,
            }));
        }
    }
    arguments
}

fn local_forward_port(preferred: Option<u16>) -> io::Result<u16> {
    if let Some(port) = preferred {
        let address = (Ipv4Addr::LOCALHOST, port);
        if TcpListener::bind(address)
            .and_then(|_tcp| UdpSocket::bind(address))
            .is_ok()
        {
            return Ok(port);
        }
    }
    for _ in 0..16 {
        let tcp = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = tcp.local_addr()?.port();
        match UdpSocket::bind((Ipv4Addr::LOCALHOST, port)) {
            Ok(_) => return Ok(port),
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AddrInUse,
        "no local TCP/UDP forwarding port",
    ))
}

fn forward_is_listening(port: u16) -> bool {
    let address = (Ipv4Addr::LOCALHOST, port);
    // EasyTier 2.6.4 registers the instance RPC after binding its startup forwards.
    // The socket probes also catch custom builds that silently omit forwarding.
    matches!(TcpListener::bind(address), Err(error) if error.kind() == io::ErrorKind::AddrInUse)
        && matches!(UdpSocket::bind(address), Err(error) if error.kind() == io::ErrorKind::AddrInUse)
}

fn base_arguments(room: &RoomCode, relays: &[String]) -> Vec<Argument> {
    let mut arguments = Vec::with_capacity(relays.len() + 8);
    for relay in relays {
        arguments.push(Argument::PublicServer(relay.clone().into()));
    }
    arguments.push(Argument::NetworkName(room.network_name().into()));
    arguments.push(Argument::NetworkSecret(room.network_secret().into()));
    arguments.push(Argument::MultiThread);
    arguments.push(Argument::LatencyFirst);
    arguments
}

pub struct Tunnel {
    process: EasyTierProcess,
    role: Role,
    port: u16,
    room: RoomCode,
    core: PathBuf,
    cli: PathBuf,
    relays: Vec<String>,
    host: Option<HostCandidate>,
    local_port: Option<u16>,
    missed_host: u8,
    missed_rpc: u8,
    last_remote: Option<SocketAddr>,
    forward_deadline: Option<Instant>,
    logs: Arc<Logs>,
}

impl Tunnel {
    pub fn start(config: TunnelConfig, logs: Arc<Logs>) -> Result<Self, TunnelError> {
        let TunnelConfig {
            core,
            cli,
            room,
            role,
            port,
            relays,
        } = config;
        let arguments = match role {
            Role::Host => host_arguments(&room, &relays, port),
            Role::Guest => guest_arguments(&room, &relays, port, None),
        };
        let process = spawn(
            LaunchConfig {
                core: core.clone(),
                cli: cli.clone(),
                arguments,
            },
            Arc::clone(&logs),
        )?;
        let tunnel = Self {
            process,
            role,
            port,
            room,
            core,
            cli,
            relays,
            host: None,
            local_port: None,
            missed_host: 0,
            missed_rpc: 0,
            last_remote: None,
            forward_deadline: None,
            logs,
        };
        if role == Role::Host {
            tunnel.wait_for_host(port)?;
        }
        Ok(tunnel)
    }

    pub fn restart(&mut self, port: u16) -> Result<(), TunnelError> {
        let arguments = match self.role {
            Role::Host => host_arguments(&self.room, &self.relays, port),
            Role::Guest => guest_arguments(&self.room, &self.relays, port, None),
        };
        self.replace_process(arguments)?;
        if self.role == Role::Host
            && let Err(error) = self.wait_for_host(port)
        {
            self.process.kill();
            return Err(error);
        }
        self.port = port;
        self.host = None;
        self.local_port = None;
        self.missed_host = 0;
        self.last_remote = None;
        self.forward_deadline = None;
        Ok(())
    }

    fn wait_for_host(&self, port: u16) -> Result<(), TunnelError> {
        let deadline = Instant::now() + READY_TIMEOUT;
        let expected = host_hostname(port);
        loop {
            if !self.is_alive() {
                return Err(TunnelError::Status(CORE_EXITED.to_owned()));
            }
            let peers = self.parse_members(
                self.process
                    .peers_json_with_timeout(deadline.saturating_duration_since(Instant::now())),
            );
            let reason = match peers {
                Ok(peers)
                    if peers.iter().any(|peer| {
                        peer.is_local
                            && peer.hostname == expected
                            && peer.address == Some(HOST_ADDRESS)
                    }) && self.is_alive() =>
                {
                    return Ok(());
                }
                Ok(_) => "the expected local host was absent from the peer list".to_owned(),
                Err(error) => error.to_string(),
            };
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(TunnelError::Status(format!(
                    "EasyTier did not become ready for host port {port}: {reason}"
                )));
            }
            thread::sleep(STARTUP_RETRY.min(remaining));
        }
    }

    fn replace_process(&mut self, arguments: Vec<Argument>) -> Result<(), TunnelError> {
        self.process.kill();
        self.spawn_replacement(arguments)
    }

    fn spawn_replacement(&mut self, arguments: Vec<Argument>) -> Result<(), TunnelError> {
        self.missed_rpc = 0;
        self.process = spawn(
            LaunchConfig {
                core: self.core.clone(),
                cli: self.cli.clone(),
                arguments,
            },
            Arc::clone(&self.logs),
        )?;
        Ok(())
    }

    pub fn poll(&mut self) -> Result<Option<HostCandidate>, TunnelError> {
        if self.role == Role::Host {
            return Ok(None);
        }
        self.poll_snapshot().map(|(host, _)| host)
    }

    pub(crate) fn poll_snapshot(
        &mut self,
    ) -> Result<(Option<HostCandidate>, Vec<EasyTierMember>), TunnelError> {
        if !self.is_alive() {
            return Err(TunnelError::Status(CORE_EXITED.to_owned()));
        }
        let result = self.members();
        if !self.is_alive() {
            return Err(TunnelError::Status(CORE_EXITED.to_owned()));
        }
        let peers = match result {
            Ok(peers) => {
                self.missed_rpc = 0;
                peers
            }
            Err(_) if self.missed_rpc < 2 => {
                self.missed_rpc += 1;
                return Ok((self.host.clone(), Vec::new()));
            }
            Err(error) => return Err(error),
        };
        let host = match self.role {
            Role::Host => None,
            Role::Guest => self.update_guest(&peers)?,
        };
        Ok((host, peers))
    }

    fn update_guest(
        &mut self,
        peers: &[EasyTierMember],
    ) -> Result<Option<HostCandidate>, TunnelError> {
        let port_override = (self.port != 0).then_some(self.port);
        let discovered = match discover_host(peers, port_override) {
            Ok(discovered) => discovered,
            Err(()) => {
                self.process.kill();
                self.host = None;
                return Err(TunnelError::Status(
                    "Multiple hosts found. Use the host-port option to disambiguate.".into(),
                ));
            }
        };
        let Some((host, remote_port)) = discovered else {
            self.missed_host = self.missed_host.saturating_add(1);
            if self.missed_host >= 3 && self.last_remote.take().is_some() {
                self.host = None;
                self.forward_deadline = None;
                self.replace_process(guest_arguments(&self.room, &self.relays, 0, None))?;
            }
            return Ok(self.host.clone());
        };
        self.missed_host = 0;
        let remote = SocketAddr::from((host.address, remote_port));
        if self.last_remote != Some(remote) {
            self.start_guest_forward(remote)?;
            return Ok(None);
        }
        if let (Some(deadline), Some(port)) = (self.forward_deadline, self.local_port) {
            if !forward_is_listening(port) {
                if Instant::now() < deadline {
                    return Ok(None);
                }
                return Err(TunnelError::Status(format!(
                    "EasyTier TCP/UDP forwarding did not become ready on 127.0.0.1:{port}."
                )));
            }
            self.forward_deadline = None;
        }
        self.host = Some(host.clone());
        Ok(Some(host))
    }

    fn start_guest_forward(&mut self, remote: SocketAddr) -> Result<(), TunnelError> {
        self.process.kill();
        self.host = None;
        let local_port = local_forward_port(self.local_port).map_err(|error| {
            TunnelError::Status(format!("Could not find a free forwarding port: {error}"))
        })?;
        let arguments = guest_arguments(&self.room, &self.relays, local_port, Some(remote));
        self.spawn_replacement(arguments)?;
        self.local_port = Some(local_port);
        self.last_remote = Some(remote);
        self.forward_deadline = Some(Instant::now() + READY_TIMEOUT);
        Ok(())
    }

    pub fn forwarded_ports(&self) -> Option<(u16, u16)> {
        self.host.as_ref()?;
        Some((self.local_port?, self.last_remote?.port()))
    }

    pub fn peers(&self) -> Result<Vec<EasyTierMember>, TunnelError> {
        self.members()
    }

    pub fn host(&self) -> Option<&HostCandidate> {
        self.host.as_ref()
    }

    pub fn role(&self) -> Role {
        self.role
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn is_alive(&self) -> bool {
        self.process.is_alive()
    }

    pub fn stop(&mut self) {
        self.process.kill();
    }

    fn members(&self) -> Result<Vec<EasyTierMember>, TunnelError> {
        self.parse_members(self.process.peers_json())
    }

    fn parse_members(&self, json: io::Result<String>) -> Result<Vec<EasyTierMember>, TunnelError> {
        let json = json.map_err(|source| TunnelError::Io {
            path: self.cli.clone(),
            source,
        })?;
        parse_peers(&json).ok_or_else(|| TunnelError::Status(STATUS_MESSAGE.to_owned()))
    }
}

#[cfg(test)]
mod tests;
