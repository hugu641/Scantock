//! Adresses réseau locales et annonce mDNS (`_scantock._tcp.local.`).

use std::net::{IpAddr, Ipv4Addr};

use mdns_sd::{ServiceDaemon, ServiceInfo};

/// Type de service mDNS annoncé par Scantock.
pub const SERVICE_MDNS: &str = "_scantock._tcp.local.";

/// Priorité d'affichage d'une adresse (les réseaux domestiques d'abord).
fn priorite(ip: &Ipv4Addr) -> u8 {
    let o = ip.octets();
    match o {
        [192, 168, ..] => 0,
        [10, ..] => 1,
        [172, 17..=31, ..] => 3, // souvent Docker / machines virtuelles
        [172, 16, ..] => 2,
        _ => 4,
    }
}

/// Adresses IPv4 de la machine sur le réseau local (hors boucle locale).
pub fn adresses_locales() -> Vec<Ipv4Addr> {
    let mut ips: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(ip) if !ip.is_loopback() && !ip.is_link_local() && !ip.is_unspecified() => {
                Some(ip)
            }
            _ => None,
        })
        .collect();
    ips.sort_by_key(priorite);
    ips.dedup();
    ips
}

/// Nom d'hôte de la machine (meilleur effort, sans dépendance).
pub fn nom_hote() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "scantock".to_string())
}

/// Annonce le serveur sur le réseau local. Renvoie le démon à arrêter à la fin.
pub fn annoncer(
    port_http: u16,
    port_https: Option<u16>,
    empreinte: Option<&str>,
) -> Option<ServiceDaemon> {
    let demon = match ServiceDaemon::new() {
        Ok(d) => d,
        Err(e) => {
            tracing::warn!("mDNS indisponible : {e}");
            return None;
        }
    };
    let hote = nom_hote();
    // Nom d'hôte mDNS : uniquement lettres, chiffres et tirets.
    let hote_mdns: String = hote
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let mut proprietes: Vec<(&str, String)> = vec![
        ("version", env!("CARGO_PKG_VERSION").to_string()),
        ("http", port_http.to_string()),
    ];
    if let Some(p) = port_https {
        proprietes.push(("https", p.to_string()));
    }
    if let Some(e) = empreinte {
        proprietes.push(("fp", e.to_string()));
    }
    let port = port_https.unwrap_or(port_http);
    let info = match ServiceInfo::new(
        SERVICE_MDNS,
        &format!("Scantock {hote}"),
        &format!("{hote_mdns}.local."),
        "",
        port,
        &proprietes[..],
    ) {
        Ok(i) => i.enable_addr_auto(),
        Err(e) => {
            tracing::warn!("mDNS : service invalide : {e}");
            return None;
        }
    };
    if let Err(e) = demon.register(info) {
        tracing::warn!("mDNS : annonce impossible : {e}");
        return None;
    }
    tracing::info!("serveur annoncé en mDNS ({SERVICE_MDNS})");
    Some(demon)
}
