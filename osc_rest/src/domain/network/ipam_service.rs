use ipnet::IpNet;
use serde::Deserialize;
use std::net::{IpAddr, Ipv4Addr};

pub struct Subnet {
    pub network: IpNet,
    pub gateway: IpAddr,
}

impl Subnet {
    pub fn bounds(&self) -> (IpAddr, IpAddr) {
        match self.network {
            IpNet::V4(net) if net.prefix_len() <= 30 => (
                Ipv4Addr::from(u32::from(net.network()) + 1).into(),
                Ipv4Addr::from(u32::from(net.broadcast()) - 1).into(),
            ),
            net => (net.network(), net.broadcast()),
        }
    }

    pub fn usable(&self, ip: IpAddr) -> bool {
        let (first, last) = self.bounds();
        self.network.contains(&ip) && ip >= first && ip <= last && ip != self.gateway
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Status {
    Free,
    Allocated,
    Reserved,
    DhcpDynamic,
    Stale,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Free => "FREE",
            Self::Allocated => "ALLOCATED",
            Self::Reserved => "RESERVED",
            Self::DhcpDynamic => "DHCP_DYNAMIC",
            Self::Stale => "STALE",
        }
    }
}

pub fn valid_mac(value: &str) -> bool {
    value.len() == 17
        && value
            .split(':')
            .all(|part| part.len() == 2 && part.bytes().all(|byte| byte.is_ascii_hexdigit()))
}
