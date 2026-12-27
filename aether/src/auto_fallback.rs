//! What --auto tries once every MASQUE wave has failed: WireGuard, then Psiphon.
//!
//! Each is tried before the SOCKS port is handed to it, so a failure here leaves the
//! listeners with --auto, which goes back to MASQUE.

use std::time::Duration;

use crate::modes::Listeners;
use crate::{aethernoize, lastconn, prober, wg_prober, wireguard};

/// Marks a `masque` protocol that --auto chose itself, not the user's --masque.
pub(crate) const DEFAULTED_PROTOCOL: &str = "AETHER_AUTO_DEFAULTED_PROTOCOL";

/// The fallbacks run on the first failed round and every third one after it, so a
/// network that is down does not have an account registered over and over.
const EVERY_ROUNDS: u32 = 3;
const WG_SCAN_LIMIT: Duration = Duration::from_secs(60);
const PSIPHON_START_LIMIT: Duration = Duration::from_secs(180);
const WG_QUICK_PORTS: &[u16] = &[2408, 500, 1701, 4500];

/// What the user asked for that rules out changing the protocol under them.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Choices {
    pub protocol: bool,
    pub transport: bool,
    pub peer: bool,
    pub zero_trust: bool,
    pub carrier: bool,
}

impl Choices {
    pub fn allow_fallback(self) -> bool {
        !(self.protocol || self.transport || self.peer || self.zero_trust || self.carrier)
    }
}

/// Tunnels that connected but carried nothing also lead to the fallbacks, after this many
/// in a row.
const STALLS_BEFORE_FALLBACK: u32 = 6;

pub(crate) fn due_after_stalls(stalls: u32) -> bool {
    stalls > 0 && stalls % STALLS_BEFORE_FALLBACK == 0
}

pub(crate) fn due(failed_rounds: u32) -> bool {
    failed_rounds % EVERY_ROUNDS == 1
}

/// Scans for a WireGuard endpoint and, if one answers, remembers it for `run_wireguard`.
/// Returns the identity and the last-connection path to run it with.
async fn find_wireguard(base_config: &str) -> Option<(crate::account::Identity, String)> {
    let config_path = crate::provision::warp_config_path(base_config);
    let identity = match crate::provision::load_or_provision_warp(&config_path).await {
        Ok(identity) => identity,
        Err(e) => {
            log::warn!("[-] auto: no wireguard identity: {e}");
            return None;
        }
    };
    let ip = crate::settings::var("AETHER_IP")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(|v| prober::IpScan::parse(&v))
        .unwrap_or(prober::IpScan::V4);
    let primary = crate::settings::var("AETHER_NOIZE").unwrap_or_else(|_| "firewall".to_string());
    for profile in [primary.as_str(), "dns"] {
        let probe = wg_prober::WgProbe {
            private_key: std::sync::Arc::new(identity.private_key_bytes().ok()?),
            peer_public_key: std::sync::Arc::new(identity.peer_public_key_bytes().ok()?),
            client_id: identity.client_id,
            local_ipv4: identity.local_ipv4().ok()?,
            local_ipv6: identity.ipv6.split('/').next().and_then(|s| s.parse().ok()),
            aethernoize: aethernoize::from_profile(profile),
            ports: WG_QUICK_PORTS
                .iter()
                .copied()
                .filter(|p| wireguard::WG_PORTS.contains(p))
                .collect(),
            ip,
            excluded: Default::default(),
        };
        let scan = wg_prober::hunt_best_wg_endpoint(&probe, wg_prober::WgScanMode::Turbo);
        match tokio::time::timeout(WG_SCAN_LIMIT, scan).await {
            Ok(Ok(found)) => {
                let peer = std::net::SocketAddr::new(found.ip, found.port).to_string();
                log::info!("[+] auto: wireguard answers at {peer} (profile {profile})");
                let path = crate::provision::lastconn_path(&config_path);
                lastconn::save(&path, &peer, profile, lastconn::CARRIER_WIREGUARD);
                return Some((identity, path));
            }
            Ok(Err(e)) => log::warn!("[-] auto: wireguard ({profile}) did not answer: {e}"),
            Err(_) => log::warn!("[-] auto: wireguard ({profile}) scan timed out"),
        }
    }
    None
}

async fn psiphon_starts(base_config: &str) -> bool {
    if crate::psiphon::binary().is_none() {
        log::info!("[*] auto: no psiphon core found; skipping psiphon");
        return false;
    }
    let state = crate::psiphon::state_dir(base_config);
    match tokio::time::timeout(PSIPHON_START_LIMIT, crate::psiphon::can_start(&state)).await {
        Ok(Ok(())) => true,
        Ok(Err(e)) => {
            log::warn!("[-] auto: psiphon did not start: {e}");
            false
        }
        Err(_) => {
            log::warn!("[-] auto: psiphon did not connect in time");
            false
        }
    }
}

/// The fallback that answered.
pub(crate) enum Fallback {
    WireGuard(Box<crate::account::Identity>, String),
    Psiphon,
}

/// Tries each fallback in turn. Psiphon cannot feed a TUN device, so `tun` leaves it out.
pub(crate) async fn find(base_config: &str, tun: bool) -> Option<Fallback> {
    log::warn!("[-] auto: no MASQUE strategy answered; trying wireguard");
    if let Some((identity, path)) = find_wireguard(base_config).await {
        return Some(Fallback::WireGuard(Box::new(identity), path));
    }
    if !tun && psiphon_starts(base_config).await {
        return Some(Fallback::Psiphon);
    }
    None
}

/// Runs the session on `fallback` until it ends.
pub(crate) async fn run(
    fallback: Fallback,
    listeners: Listeners,
    base_config: &str,
) -> crate::error::Result<()> {
    match fallback {
        Fallback::WireGuard(identity, lastconn_path) => {
            log::info!("[+] auto: switching to wireguard");
            // Nothing may stop to ask: the endpoint was just found.
            for (key, value) in [("AETHER_QUICK_RECONNECT", "1"), ("AETHER_SCAN", "turbo")] {
                if crate::settings::var(key).is_err() {
                    crate::settings::set(key, value);
                }
            }
            Box::pin(crate::modes::wireguard::run_wireguard(
                *identity,
                listeners,
                lastconn_path,
            ))
            .await
        }
        Fallback::Psiphon => {
            log::info!("[+] auto: switching to psiphon");
            let socks = listeners.into_socks();
            let listen = socks.local_addr()?;
            let state = crate::psiphon::state_dir(base_config);
            crate::psiphon::run_only(socks, listen, state).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_user_choice_rules_out_the_fallback() {
        assert!(Choices::default().allow_fallback());
        let each = [
            Choices {
                protocol: true,
                ..Default::default()
            },
            Choices {
                transport: true,
                ..Default::default()
            },
            Choices {
                peer: true,
                ..Default::default()
            },
            Choices {
                zero_trust: true,
                ..Default::default()
            },
            Choices {
                carrier: true,
                ..Default::default()
            },
        ];
        assert!(each.iter().all(|c| !c.allow_fallback()));
    }

    #[test]
    fn the_fallback_is_due_on_the_first_failed_round_and_every_third() {
        let due_at: Vec<u32> = (1..=8).filter(|&n| due(n)).collect();
        assert_eq!(due_at, [1, 4, 7]);
        let after: Vec<u32> = (0..=13).filter(|&n| due_after_stalls(n)).collect();
        assert_eq!(after, [6, 12]);
    }
}
