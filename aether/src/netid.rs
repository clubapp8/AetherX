//! Which network the device is on, so that what worked there can be remembered apart
//! from the others.
//!
//! In order: the id the host app gives (--network-id, the operator's MCC and MNC on a
//! phone), else on Linux and Android the default gateway, else the local IPv4 /24.
//! Addresses are only kept as a short hash.

use std::net::Ipv4Addr;

use ring::digest::{digest, SHA256};

const GIVEN: &str = "AETHER_NETWORK_ID";
const MAX_NAME: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NetworkId {
    /// A mobile operator, as `432-35`.
    Operator(String),
    /// Any other name the host app gives.
    Named(String),
    /// Hash of the gateway's interface, address and, where known, MAC.
    Gateway(String),
    /// Hash of the local /24. Weak: many home routers hand out the same one.
    Subnet(String),
}

impl std::fmt::Display for NetworkId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Operator(v) => write!(f, "cell-{v}"),
            Self::Named(v) => write!(f, "name-{v}"),
            Self::Gateway(v) => write!(f, "gw-{v}"),
            Self::Subnet(v) => write!(f, "lan-{v}"),
        }
    }
}

/// The id of the network in use, None when it cannot be told.
pub fn current() -> Option<NetworkId> {
    if let Some(id) = crate::settings::var(GIVEN).ok().and_then(|v| given(&v)) {
        return Some(id);
    }
    detect()
}

/// Reads a --network-id value: five or six digits (with or without `-`) are an MCC and MNC,
/// anything else is a name, kept to letters, digits, `-` and `_`.
fn given(raw: &str) -> Option<NetworkId> {
    let raw = raw.trim();
    let digits: String = raw.chars().filter(|c| *c != '-').collect();
    if (5..=6).contains(&digits.len()) && digits.chars().all(|c| c.is_ascii_digit()) {
        let (mcc, mnc) = digits.split_at(3);
        return Some(NetworkId::Operator(format!("{mcc}-{mnc}")));
    }
    let name: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(MAX_NAME)
        .collect::<String>()
        .to_ascii_lowercase();
    (!name.is_empty()).then_some(NetworkId::Named(name))
}

fn short_hash(text: &str) -> String {
    hex::encode(&digest(&SHA256, text.as_bytes()).as_ref()[..8])
}

/// The default route with the lowest metric in the text of /proc/net/route.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn default_gateway(routes: &str) -> Option<(String, Ipv4Addr)> {
    const HAS_GATEWAY: u32 = 0x2;
    routes
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            let hex = |i: usize| u32::from_str_radix(f.get(i)?, 16).ok();
            let (dest, gateway, flags, mask) = (hex(1)?, hex(2)?, hex(3)?, hex(7)?);
            let metric: u32 = f.get(6)?.parse().ok()?;
            (dest == 0 && mask == 0 && flags & HAS_GATEWAY != 0).then(|| {
                // The kernel prints the address's bytes as one native integer.
                (
                    metric,
                    f[0].to_string(),
                    Ipv4Addr::from(gateway.to_ne_bytes()),
                )
            })
        })
        .min_by_key(|(metric, ..)| *metric)
        .map(|(_, iface, gateway)| (iface, gateway))
}

/// The MAC of `ip` on `iface` in the text of /proc/net/arp.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn gateway_mac(arp: &str, iface: &str, ip: Ipv4Addr) -> Option<String> {
    let ip = ip.to_string();
    arp.lines().skip(1).find_map(|line| {
        let f: Vec<&str> = line.split_whitespace().collect();
        (f.len() >= 6 && f[0] == ip && f[5] == iface && f[3] != "00:00:00:00:00:00")
            .then(|| f[3].to_ascii_lowercase())
    })
}

/// Android 10 and later keeps /proc/net from apps, so there the app has to give the id,
/// and no gateway is found.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn detect() -> Option<NetworkId> {
    let routes = std::fs::read_to_string("/proc/net/route").ok()?;
    let (iface, gateway) = default_gateway(&routes)?;
    let arp = std::fs::read_to_string("/proc/net/arp").unwrap_or_default();
    let mac = gateway_mac(&arp, &iface, gateway).unwrap_or_default();
    Some(NetworkId::Gateway(short_hash(&format!(
        "{iface}|{gateway}|{mac}"
    ))))
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn detect() -> Option<NetworkId> {
    subnet(crate::tun::local_egress_snapshot().local_v4?)
}

#[cfg(any(not(any(target_os = "linux", target_os = "android")), test))]
fn subnet(local: Ipv4Addr) -> Option<NetworkId> {
    let [a, b, c, _] = local.octets();
    (!local.is_loopback()).then(|| NetworkId::Subnet(short_hash(&format!("{a}.{b}.{c}"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_given_id_is_an_operator_or_a_safe_name() {
        let operator = Some(NetworkId::Operator("432-35".into()));
        assert_eq!(given("43235"), operator);
        assert_eq!(given(" 432-35 "), operator);
        assert_eq!(
            given("Home Wi-Fi/../x"),
            Some(NetworkId::Named("homewi-fix".into()))
        );
        assert_eq!(given(" ./ "), None);
    }

    #[test]
    fn the_lowest_metric_default_route_names_the_gateway() {
        let gw = |ip: [u8; 4]| format!("{:08X}", u32::from_ne_bytes(ip));
        let routes = format!(
            "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT\n\
             wlan0 00000000 {} 0003 0 0 600 00000000 0 0 0\n\
             eth0 00000000 {} 0003 0 0 100 00000000 0 0 0\n\
             tun0 00000000 00000000 0001 0 0 0 00000080 0 0 0\n",
            gw([192, 168, 1, 1]),
            gw([10, 0, 0, 1]),
        );
        assert_eq!(
            default_gateway(&routes),
            Some(("eth0".to_string(), Ipv4Addr::new(10, 0, 0, 1)))
        );
        assert_eq!(default_gateway("Iface\n"), None);

        let arp = "IP address HW type Flags HW address Mask Device\n\
                   10.0.0.1 0x1 0x2 AA:BB:CC:00:11:22 * eth0\n";
        assert_eq!(
            gateway_mac(arp, "eth0", Ipv4Addr::new(10, 0, 0, 1)).as_deref(),
            Some("aa:bb:cc:00:11:22")
        );
        assert_eq!(gateway_mac(arp, "wlan0", Ipv4Addr::new(10, 0, 0, 1)), None);
    }

    #[test]
    fn the_subnet_id_ignores_the_host_part_and_hides_the_address() {
        let id = subnet(Ipv4Addr::new(192, 168, 1, 20));
        assert_eq!(id, subnet(Ipv4Addr::new(192, 168, 1, 99)));
        assert_ne!(id, subnet(Ipv4Addr::new(192, 168, 2, 20)));
        assert!(!id.expect("id").to_string().contains("192"));
        assert_eq!(subnet(Ipv4Addr::LOCALHOST), None);
    }
}
