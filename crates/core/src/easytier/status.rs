//! Ported from burningtnt/Terracotta@694980b src/easytier/mod.rs (member model and CLI peer parsing).
//! Supports flat EasyTier 2.6.4 peers and the older grouped route output.

use std::net::Ipv4Addr;

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum NatType {
    Public,
    NoPat,
    FullCone,
    Restricted,
    PortRestricted,
    Symmetric,
    SymUdpFirewall,
    SymmetricEasyInc,
    SymmetricEasyDec,
    Unknown,
}

impl NatType {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Public" => Some(Self::Public),
            "NoPat" => Some(Self::NoPat),
            "FullCone" => Some(Self::FullCone),
            "Restricted" => Some(Self::Restricted),
            "PortRestricted" => Some(Self::PortRestricted),
            "Symmetric" => Some(Self::Symmetric),
            "SymUdpFirewall" => Some(Self::SymUdpFirewall),
            "SymmetricEasyInc" => Some(Self::SymmetricEasyInc),
            "SymmetricEasyDec" => Some(Self::SymmetricEasyDec),
            "Unknown" => Some(Self::Unknown),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PeerRoute {
    Local,
    P2p,
    Relay,
    Unknown,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EasyTierMember {
    pub hostname: String,
    pub address: Option<Ipv4Addr>,
    pub is_local: bool,
    pub nat: NatType,
    pub route: PeerRoute,
    pub latency_ms: Option<u32>,
}

pub fn parse_peers(json: &str) -> Option<Vec<EasyTierMember>> {
    let value: Value = serde_json::from_str(json).ok()?;
    let mut members = Vec::new();
    for entry in value.as_array()? {
        if let Some(route) = entry.get("route") {
            for member in route.as_array()? {
                members.push(parse_member(member)?);
            }
        } else {
            members.push(parse_member(entry)?);
        }
    }
    Some(members)
}

fn parse_ms(raw: &str) -> Option<u32> {
    let trimmed = raw
        .trim()
        .trim_end_matches("ms")
        .trim_end_matches("MS")
        .trim();
    let value: f64 = trimmed.parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some(value.round() as u32)
}

fn parse_latency(member: &Value, cost: &str) -> Option<u32> {
    if let Some(lat) = member.get("lat_ms") {
        if let Some(num) = lat.as_f64()
            && num.is_finite()
            && num >= 0.0
        {
            return Some(num.round() as u32);
        }
        if let Some(text) = lat.as_str()
            && let Some(ms) = parse_ms(text)
        {
            return Some(ms);
        }
    }
    parse_ms(cost)
}

fn parse_route(cost: &str) -> PeerRoute {
    let lower = cost.trim().to_ascii_lowercase();
    if lower == "local" {
        PeerRoute::Local
    } else if lower.contains("p2p") || lower == "direct" {
        PeerRoute::P2p
    } else if lower.contains("relay") {
        PeerRoute::Relay
    } else {
        PeerRoute::Unknown
    }
}

fn parse_member(member: &Value) -> Option<EasyTierMember> {
    let hostname = member.get("hostname")?.as_str()?.to_owned();
    let address = member.get("ipv4")?.as_str()?.parse().ok();
    let nat = member
        .get("nat_type")?
        .as_str()
        .and_then(NatType::from_name)
        .unwrap_or(NatType::Unknown);
    let cost = member.get("cost")?.as_str()?;
    let route = parse_route(cost);
    let is_local = route == PeerRoute::Local;
    let latency_ms = if is_local {
        None
    } else {
        parse_latency(member, cost)
    };
    Some(EasyTierMember {
        hostname,
        address,
        is_local,
        nat,
        route,
        latency_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_easytier_264_peers_with_route_and_latency() {
        let json = r#"[
            {"hostname":"guest","ipv4":"","cost":"Local","nat_type":"Unknown","lat_ms":"-"},
            {"hostname":"cuprum-host-24444","ipv4":"10.42.0.7","cost":"p2p","nat_type":"NewNat","lat_ms":"18.6"},
            {"hostname":"relay-peer","ipv4":"10.42.0.8","cost":"relay(1)","nat_type":"Symmetric","lat_ms":64.2}
        ]"#;
        let members = parse_peers(json).unwrap();
        assert!(members[0].is_local);
        assert_eq!(members[0].route, PeerRoute::Local);
        assert_eq!(members[0].latency_ms, None);
        assert_eq!(members[0].address, None);

        assert!(!members[1].is_local);
        assert_eq!(members[1].address, Some(Ipv4Addr::new(10, 42, 0, 7)));
        assert_eq!(members[1].route, PeerRoute::P2p);
        assert_eq!(members[1].latency_ms, Some(19));

        assert_eq!(members[2].route, PeerRoute::Relay);
        assert_eq!(members[2].latency_ms, Some(64));
    }

    #[test]
    fn parses_the_local_node() {
        let json = r#"[{"route":[{"hostname":"laptop","ipv4":"10.126.126.1","cost":"Local","nat_type":"Unknown"}]}]"#;
        let members = parse_peers(json).unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].hostname, "laptop");
        assert_eq!(members[0].address, Some(Ipv4Addr::new(10, 126, 126, 1)));
        assert!(members[0].is_local);
        assert_eq!(members[0].route, PeerRoute::Local);
        assert_eq!(members[0].nat, NatType::Unknown);
    }

    #[test]
    fn parses_remote_peers_and_rejects_bad_input() {
        let json = r#"[{"route":[{"hostname":"peer","ipv4":"10.126.126.2","cost":"12.4 ms","nat_type":"FullCone"}]}]"#;
        let members = parse_peers(json).unwrap();
        assert_eq!(members[0].hostname, "peer");
        assert!(!members[0].is_local);
        assert_eq!(members[0].route, PeerRoute::Unknown);
        assert_eq!(members[0].latency_ms, Some(12));
        assert_eq!(members[0].nat, NatType::FullCone);

        assert!(parse_peers("not json").is_none());
    }
}
