//! Coordinates room and tunnel operations on the Hub.

use std::io;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use super::{Hub, HubError};
use crate::easytier::{self, DEFAULT_RELAYS, EasyTierMember, Role, Tunnel, TunnelConfig};
use crate::multiplayer::{
    CHANGE_WINDOW, MultiplayerState, PortDecision, PortError, PortUpdate, RoomRole,
    SAMPLE_INTERVAL, TunnelState, choose_host_port, ensure_port_available,
};
use crate::network::{DownloadProgress, Network};
use crate::room::RoomCode;

pub struct EasyTierDownload {
    network: Network,
    app_data: PathBuf,
}

impl EasyTierDownload {
    pub fn run(
        self,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<easytier::Status, HubError> {
        easytier::ensure_installed_with_progress(&self.network, &self.app_data, progress)
            .map(|detection| detection.status)
            .map_err(HubError::EasyTier)
    }
}

impl Hub {
    pub fn multiplayer_state(&self) -> &MultiplayerState {
        &self.multiplayer
    }

    pub fn set_multiplayer_core_path(&mut self, path: Option<PathBuf>) -> Result<(), HubError> {
        let mut settings = self.multiplayer.clone();
        settings.core_path = path;
        settings.save(&self.app_data).map_err(HubError::Io)?;
        self.multiplayer = settings;
        Ok(())
    }

    pub fn core_ready(&self) -> easytier::Status {
        easytier::detect_managed(&self.app_data).status
    }

    pub fn prepare_easytier_with_progress(
        &self,
        progress: &mut dyn FnMut(DownloadProgress),
    ) -> Result<easytier::Status, HubError> {
        match self.plan_easytier_download()? {
            Some(download) => download.run(progress),
            None => Ok(easytier::Status::Complete),
        }
    }

    pub fn plan_easytier_download(&self) -> Result<Option<EasyTierDownload>, HubError> {
        let ready = self.core_ready() == easytier::Status::Complete
            || self.multiplayer.core_path.as_deref().is_some_and(|path| {
                easytier::detect_custom(path).status == easytier::Status::Complete
            });
        if ready {
            return Ok(None);
        }
        let network = self.network.clone().ok_or(HubError::NetworkUnavailable)?;
        Ok(Some(EasyTierDownload {
            network,
            app_data: self.app_data.clone(),
        }))
    }

    pub fn can_create_tunnel(&self) -> bool {
        cfg!(not(windows)) || crate::platform::elevated()
    }

    pub fn room_code(&self) -> Option<String> {
        self.room.as_ref().map(RoomCode::encode)
    }

    pub fn tunnel_peers(&self) -> Result<Vec<EasyTierMember>, HubError> {
        match &self.tunnel {
            Some(tunnel) => tunnel.peers().map_err(HubError::Tunnel),
            None => Ok(Vec::new()),
        }
    }

    pub fn tunnel_virtual_ip(&self) -> Option<Ipv4Addr> {
        let tunnel = self.tunnel.as_ref()?;
        match tunnel.role() {
            Role::Host => Some(Ipv4Addr::new(10, 144, 144, 1)),
            Role::Guest => tunnel.host().map(|host| host.address),
        }
    }

    pub fn tunnel_state(&mut self) -> TunnelState {
        if self.tunnel_started.is_none() {
            return TunnelState::Idle;
        }
        let Some(tunnel) = self.tunnel.as_mut() else {
            return TunnelState::Idle;
        };
        if !tunnel.is_alive() {
            return TunnelState::Failed(
                "The EasyTier core exited. Open the log for the reason.".to_owned(),
            );
        }
        let role = tunnel.role();

        let candidate = match tunnel.poll() {
            Ok(candidate) => candidate,
            Err(error) => return TunnelState::Failed(error.to_string()),
        };
        if role == Role::Guest
            && let (Some(host), Some((local_port, port))) = (&candidate, tunnel.forwarded_ports())
        {
            return TunnelState::Connected {
                virtual_ip: host.address,
                port,
                local_port: Some(local_port),
            };
        }
        let port = tunnel.port();
        let peers = if candidate.is_none() && role == Role::Host {
            tunnel.peers().map(|peers| peers.len()).unwrap_or(0)
        } else {
            0
        };
        Self::polled_tunnel_state(role, port, peers)
    }

    pub fn start_host(&mut self, port: u16) -> Result<String, HubError> {
        let reported = self.game_room_port();
        let choice = choose_host_port(reported, Some(port));
        self.stop_multiplayer();
        if reported != Some(choice.port) {
            ensure_port_available(choice.port).map_err(HubError::Port)?;
        }
        let room = RoomCode::generate();
        let code = room.encode();
        let tunnel = self.start_tunnel(room, Role::Host, choice.port)?;
        self.tunnel = Some(tunnel);
        self.room = Some(room);
        self.tunnel_started = Some(Instant::now());
        self.remember_room(RoomRole::Host, &code);
        self.logs.activity(
            "Multiplayer",
            &format!("Hosting a room on port {}.", choice.port),
        );
        Ok(code)
    }

    pub fn join_room(&mut self, input: &str, port: u16) -> Result<String, HubError> {
        let room = RoomCode::parse(input)?;
        let code = room.encode();
        self.stop_multiplayer();
        let tunnel = self.start_tunnel(room, Role::Guest, port)?;
        self.tunnel = Some(tunnel);
        self.room = Some(room);
        self.tunnel_started = Some(Instant::now());
        self.remember_room(RoomRole::Guest, &code);
        self.logs
            .activity("Multiplayer", "Joined a room.");
        Ok(code)
    }

    pub fn leave_multiplayer(&mut self) {
        self.stop_multiplayer();
        self.logs.activity("Multiplayer", "Left the room.");
    }

    fn start_tunnel(&self, room: RoomCode, role: Role, port: u16) -> Result<Tunnel, HubError> {
        if cfg!(windows) && !crate::platform::elevated() {
            return Err(HubError::Elevation);
        }
        let mut detection = easytier::detect_managed(&self.app_data);
        if detection.status != easytier::Status::Complete
            && let Some(path) = &self.multiplayer.core_path
        {
            let custom = easytier::detect_custom(path);
            if custom.status == easytier::Status::Complete {
                detection = custom;
            } else {
                self.logs.error(
                    "Multiplayer",
                    &io::Error::other(format!(
                        "The custom EasyTier folder {} is incomplete.",
                        path.display()
                    )),
                );
            }
        }
        if detection.status != easytier::Status::Complete {
            let network = self.network.as_ref().ok_or(HubError::NetworkUnavailable)?;
            detection =
                easytier::ensure_installed(network, &self.app_data).map_err(HubError::EasyTier)?;
        }
        if detection.status != easytier::Status::Complete {
            return Err(HubError::Install(
                "EasyTier files are missing after extraction.".to_owned(),
            ));
        }
        let core = detection.core.ok_or_else(|| {
            HubError::Install("The EasyTier core executable was not found.".into())
        })?;
        let cli = detection.cli.ok_or_else(|| {
            HubError::Install("The EasyTier CLI executable was not found.".into())
        })?;
        let relays = self
            .multiplayer
            .relay_override
            .clone()
            .filter(|relays| !relays.is_empty())
            .unwrap_or_else(|| {
                DEFAULT_RELAYS
                    .iter()
                    .map(|relay| (*relay).to_owned())
                    .collect()
            });
        Tunnel::start(
            TunnelConfig {
                core,
                cli,
                room,
                role,
                port,
                relays,
            },
            Arc::clone(&self.logs),
        )
        .map_err(HubError::Tunnel)
    }

    fn remember_room(&mut self, role: RoomRole, code: &str) {
        self.multiplayer.set_last_room(role, code);
        if let Err(error) = self.multiplayer.save(&self.app_data) {
            self.logs.error("Multiplayer", &error);
        }
    }

    fn stop_multiplayer(&mut self) {
        if let Some(mut tunnel) = self.tunnel.take() {
            tunnel.stop();
        }
        self.room = None;
        self.tunnel_started = None;
    }

    pub fn restart_host_port(&mut self, port: u16) -> Result<String, HubError> {
        if port == 0 {
            return Err(HubError::Port(PortError::Invalid));
        }
        let Some(room) = self.room else {
            return Err(HubError::NoRoom);
        };
        let Some(old_port) = self.host_tunnel_port() else {
            return Err(HubError::NoRoom);
        };
        let code = room.encode();
        if port == old_port {
            return Ok(code);
        }
        if self.game_room_port() != Some(port) {
            ensure_port_available(port).map_err(HubError::Port)?;
        }
        let Some(tunnel) = self.tunnel.as_mut() else {
            return Err(HubError::NoRoom);
        };
        if let Err(error) = tunnel.restart(port) {
            self.logs.error(
                "Multiplayer",
                &io::Error::other(format!("Could not move the tunnel to port {port}: {error}")),
            );
            if let Err(rollback) = tunnel.restart(old_port) {
                self.logs.error(
                    "Multiplayer",
                    &io::Error::other(format!(
                        "Could not restore the tunnel on port {old_port}: {rollback}"
                    )),
                );
            }
            return Err(HubError::Tunnel(error));
        }
        self.tunnel_started = Some(Instant::now());
        self.logs
            .activity("Multiplayer", &format!("Moved the room to port {port}."));
        Ok(code)
    }

    pub fn reconcile_room_port(&mut self) -> PortUpdate {
        let Some(port) = self.host_tunnel_port() else {
            self.port_watch.reset();
            return PortUpdate::Idle;
        };
        if self.room.is_none() {
            self.port_watch.reset();
            return PortUpdate::Idle;
        }
        let sample = self.game_room_port();
        match self.port_watch.observe(port, sample, Instant::now()) {
            PortDecision::Settled => return PortUpdate::Settled,
            PortDecision::Idle => return PortUpdate::Idle,
            PortDecision::Pending => {}
            PortDecision::Confirmed(_) | PortDecision::TimedOut(_) => {}
        }
        let deadline = Instant::now() + CHANGE_WINDOW;
        loop {
            if Instant::now() >= deadline {
                self.port_watch.reset();
                self.logs.activity(
                    "Multiplayer",
                    &format!("The game port kept changing; the tunnel stays on port {port}."),
                );
                return PortUpdate::Unsettled;
            }
            thread::sleep(SAMPLE_INTERVAL);
            let sample = self.game_room_port();
            match self.port_watch.observe(port, sample, Instant::now()) {
                PortDecision::Confirmed(new_port) => return self.apply_port_change(new_port),
                PortDecision::Pending => {}
                PortDecision::Idle | PortDecision::Settled => return PortUpdate::Settled,
                PortDecision::TimedOut(_) => {
                    self.port_watch.reset();
                    self.logs.activity(
                        "Multiplayer",
                        &format!("The game port never settled; the tunnel stays on port {port}."),
                    );
                    return PortUpdate::Unsettled;
                }
            }
        }
    }

    fn apply_port_change(&mut self, port: u16) -> PortUpdate {
        self.port_watch.reset();
        match self.restart_host_port(port) {
            Ok(_) => {
                self.logs.activity(
                    "Multiplayer",
                    &format!("The room follows the game to port {port}."),
                );
                PortUpdate::Restarted { port }
            }
            Err(error) => {
                self.logs.error(
                    "Multiplayer",
                    &io::Error::other(format!(
                        "The game moved to port {port} but the tunnel could not follow: {error}"
                    )),
                );
                PortUpdate::Failed {
                    port,
                    message: error.to_string(),
                }
            }
        }
    }

    pub fn host_tunnel_port(&self) -> Option<u16> {
        self.tunnel
            .as_ref()
            .filter(|tunnel| tunnel.role() == Role::Host)
            .map(Tunnel::port)
    }

    fn polled_tunnel_state(role: Role, port: u16, peers: usize) -> TunnelState {
        match role {
            Role::Host if peers > 1 => TunnelState::Connected {
                virtual_ip: Ipv4Addr::new(10, 144, 144, 1),
                port,
                local_port: None,
            },
            Role::Guest | Role::Host => TunnelState::WaitingPeer,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connected_host_reports_the_tunnel_port() {
        let state = Hub::polled_tunnel_state(Role::Host, 25566, 2);
        assert_eq!(
            state,
            TunnelState::Connected {
                virtual_ip: Ipv4Addr::new(10, 144, 144, 1),
                port: 25566,
                local_port: None,
            }
        );
    }

    #[test]
    fn a_host_alone_is_still_waiting() {
        assert_eq!(
            Hub::polled_tunnel_state(Role::Host, 25565, 1),
            TunnelState::WaitingPeer
        );
    }

    #[test]
    fn a_guest_without_a_forward_is_waiting() {
        assert_eq!(
            Hub::polled_tunnel_state(Role::Guest, 25565, 3),
            TunnelState::WaitingPeer
        );
    }
}
