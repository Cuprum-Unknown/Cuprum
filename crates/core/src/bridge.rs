//! Experimental bridge host: framing, handshake, command policy and the fixed loopback endpoint.

pub const BRIDGE_GUID: &str = "dev.cuprum.bridge";
pub const CAP_LOGS_V1: &str = "logs.v1";

pub mod command;
pub mod handshake;
pub mod install;
pub mod logs;
pub mod mp;
pub mod proto;
pub mod server;
pub mod session;
