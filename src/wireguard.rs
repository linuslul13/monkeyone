//! WireGuard profiles in wg-quick format: detection, parsing, interface names.

use crate::trf;
use crate::lang::tr;
use std::net::IpAddr;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Peer {
    pub public_key: String,
    pub preshared_key: Option<String>,
    pub allowed_ips: Vec<String>,
    pub endpoint: Option<String>,
    pub keepalive: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct WgQuick {
    pub private_key: String,
    pub addresses: Vec<(IpAddr, u32)>,
    pub dns_servers: Vec<IpAddr>,
    pub dns_search: Vec<String>,
    pub mtu: Option<u32>,
    pub listen_port: Option<u32>,
    pub fwmark: Option<u32>,
    /// `Table = off` → no routes for AllowedIPs; `Table = <n>` → that table.
    pub table: Option<Option<u32>>,
    pub peers: Vec<Peer>,
    /// Lines NetworkManager can't do (PostUp, SaveConfig …), shown to the user.
    pub ignored: Vec<String>,
}

impl WgQuick {
    pub fn full_tunnel(&self) -> bool {
        self.peers.iter().flat_map(|p| &p.allowed_ips).any(|a| {
            let a = a.replace(' ', "");
            a == "0.0.0.0/0" || a == "::/0"
        })
    }
}

/// Quick check used by the importer to pick WireGuard vs. OpenVPN.
pub fn looks_like_wireguard(text: &str) -> bool {
    let mut interface = false;
    let mut key = false;
    for line in text.lines() {
        let l = line.trim().to_ascii_lowercase();
        if l == "[interface]" {
            interface = true;
        } else if l.starts_with("privatekey") {
            key = true;
        }
    }
    interface && key
}

fn valid_key(k: &str) -> bool {
    k.len() == 44 && k.ends_with('=') && k[..43].chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/')
}

fn parse_cidr(s: &str) -> Result<(IpAddr, u32), String> {
    let (ip, prefix) = match s.split_once('/') {
        Some((ip, p)) => (ip, Some(p)),
        None => (s, None),
    };
    let ip: IpAddr = ip.trim().parse().map_err(|_| trf!("„{s}“ ist keine gültige IP-Adresse", "“{s}” is not a valid IP address"))?;
    let max = if ip.is_ipv4() { 32 } else { 128 };
    let prefix = match prefix {
        Some(p) => p.trim().parse::<u32>().ok().filter(|p| *p <= max).ok_or_else(|| trf!("„{s}“: ungültiges Präfix", "“{s}”: invalid prefix"))?,
        None => max,
    };
    Ok((ip, prefix))
}

fn list(v: &str) -> impl Iterator<Item = &str> {
    v.split(',').map(str::trim).filter(|x| !x.is_empty())
}

pub fn parse(text: &str) -> Result<WgQuick, String> {
    #[derive(PartialEq)]
    enum Sec {
        None,
        Interface,
        Peer,
        Other,
    }
    let mut sec = Sec::None;
    let mut wg = WgQuick::default();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with('[') {
            sec = match lower.as_str() {
                "[interface]" => Sec::Interface,
                "[peer]" => {
                    wg.peers.push(Peer::default());
                    Sec::Peer
                }
                _ => {
                    wg.ignored.push(line.to_string());
                    Sec::Other
                }
            };
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            return Err(trf!("Zeile {}: „{line}“ ist keine Zuweisung", "Line {}: “{line}” is not an assignment"; n + 1));
        };
        let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
        let num = |what: &str| v.parse::<u32>().map_err(|_| trf!("Zeile {}: {what} „{v}“ ist keine Zahl", "Line {}: {what} “{v}” is not a number"; n + 1));
        match sec {
            Sec::Interface => match k.as_str() {
                "privatekey" => wg.private_key = v.to_string(),
                "address" => {
                    for a in list(v) {
                        wg.addresses.push(parse_cidr(a).map_err(|e| trf!("Zeile {}: {e}", "Line {}: {e}"; n + 1))?);
                    }
                }
                "dns" => {
                    for d in list(v) {
                        match d.parse::<IpAddr>() {
                            Ok(ip) => wg.dns_servers.push(ip),
                            Err(_) => wg.dns_search.push(d.to_string()),
                        }
                    }
                }
                "mtu" => wg.mtu = Some(num("MTU")?),
                "listenport" => wg.listen_port = Some(num("ListenPort")?),
                "fwmark" => {
                    wg.fwmark = if v.eq_ignore_ascii_case("off") {
                        None
                    } else if let Some(hex) = v.strip_prefix("0x") {
                        Some(u32::from_str_radix(hex, 16).map_err(|_| trf!("Zeile {}: FwMark „{v}“", "Line {}: FwMark “{v}”"; n + 1))?)
                    } else {
                        Some(num("FwMark")?)
                    }
                }
                "table" => {
                    wg.table = match v.to_ascii_lowercase().as_str() {
                        "auto" => None,
                        "off" => Some(None),
                        _ => Some(Some(num("Table")?)),
                    }
                }
                _ => wg.ignored.push(line.to_string()),
            },
            Sec::Peer => {
                let peer = wg.peers.last_mut().expect("peer section");
                match k.as_str() {
                    "publickey" => peer.public_key = v.to_string(),
                    "presharedkey" => peer.preshared_key = Some(v.to_string()),
                    "allowedips" => peer.allowed_ips.extend(list(v).map(String::from)),
                    "endpoint" => peer.endpoint = Some(v.to_string()),
                    "persistentkeepalive" => {
                        peer.keepalive = if v.eq_ignore_ascii_case("off") { None } else { Some(num("PersistentKeepalive")?) }
                    }
                    _ => wg.ignored.push(line.to_string()),
                }
            }
            Sec::None => return Err(trf!("Zeile {}: Eintrag vor [Interface]", "Line {}: entry before [Interface]"; n + 1)),
            Sec::Other => {}
        }
    }
    if !valid_key(&wg.private_key) {
        return Err(tr("PrivateKey fehlt oder ist kein gültiger WireGuard-Schlüssel.", "PrivateKey is missing or not a valid WireGuard key.").into());
    }
    if wg.peers.is_empty() {
        return Err(tr("Die Datei enthält keinen [Peer]-Abschnitt.", "The file has no [Peer] section.").into());
    }
    for (i, p) in wg.peers.iter().enumerate() {
        if !valid_key(&p.public_key) {
            return Err(trf!("Peer {}: PublicKey fehlt oder ist ungültig.", "Peer {}: PublicKey is missing or invalid."; i + 1));
        }
        if p.preshared_key.as_deref().is_some_and(|k| !valid_key(k)) {
            return Err(trf!("Peer {}: PresharedKey ist ungültig.", "Peer {}: PresharedKey is invalid."; i + 1));
        }
        for a in &p.allowed_ips {
            parse_cidr(a).map_err(|e| format!("Peer {}: AllowedIPs {e}", i + 1))?;
        }
    }
    Ok(wg)
}

/// The profile as wg-quick file, reduced to what `parse` understands.
#[cfg(test)]
pub fn to_conf(wg: &WgQuick) -> String {
    use std::fmt::Write;
    let mut s = format!("[Interface]\nPrivateKey = {}\n", wg.private_key);
    for (ip, prefix) in &wg.addresses {
        let _ = writeln!(s, "Address = {ip}/{prefix}");
    }
    let dns: Vec<String> = wg.dns_servers.iter().map(|d| d.to_string()).chain(wg.dns_search.iter().cloned()).collect();
    if !dns.is_empty() {
        let _ = writeln!(s, "DNS = {}", dns.join(", "));
    }
    if let Some(mtu) = wg.mtu {
        let _ = writeln!(s, "MTU = {mtu}");
    }
    if let Some(port) = wg.listen_port {
        let _ = writeln!(s, "ListenPort = {port}");
    }
    if wg.table == Some(None) {
        s.push_str("Table = off\n");
    }
    for p in &wg.peers {
        let _ = write!(s, "\n[Peer]\nPublicKey = {}\n", p.public_key);
        if let Some(k) = &p.preshared_key {
            let _ = writeln!(s, "PresharedKey = {k}");
        }
        if !p.allowed_ips.is_empty() {
            let _ = writeln!(s, "AllowedIPs = {}", p.allowed_ips.join(", "));
        }
        if let Some(e) = &p.endpoint {
            let _ = writeln!(s, "Endpoint = {e}");
        }
        if let Some(k) = p.keepalive {
            let _ = writeln!(s, "PersistentKeepalive = {k}");
        }
    }
    s
}

/// Linux interface name rules: 1–15 chars, no '/', whitespace or ':'.
fn valid_ifname(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 15
        && s != "."
        && s != ".."
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Interface name for a new profile: the file stem if valid (like wg-quick),
/// else `<prefix><name>` reduced to legal characters; unique among `taken`.
pub fn pick_ifname(file_stem: &str, name: &str, prefix: &str, taken: &[String]) -> String {
    let base = if valid_ifname(file_stem) {
        file_stem.to_string()
    } else {
        let slug: String = name
            .to_lowercase()
            .chars()
            .map(|c| match c {
                'ä' => 'a',
                'ö' => 'o',
                'ü' => 'u',
                'ß' => 's',
                c if c.is_ascii_alphanumeric() => c,
                _ => '-',
            })
            .collect::<String>()
            .split('-')
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        let prefix: String = prefix.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        let s: String = format!("{prefix}{slug}").chars().take(15).collect();
        let s = s.trim_end_matches('-').to_string();
        if valid_ifname(&s) { s } else { "wg0".into() }
    };
    if !taken.contains(&base) {
        return base;
    }
    for i in 1..100 {
        let suffix = i.to_string();
        let stem: String = base.chars().take(15 - suffix.len()).collect();
        let cand = format!("{stem}{suffix}");
        if !taken.contains(&cand) {
            return cand;
        }
    }
    base
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "YNqHbfBQKaGvzefSSuufuDvhKKtuW5+Fx3Ah6p9nQGY=";
    const PUB: &str = "mTrFiKMy4OfVZW5+iYwV2TVjCC9zr+rQgdA0V8RiBFI=";

    fn sample() -> String {
        format!(
            "[Interface]\nPrivateKey = {KEY}\nAddress = 10.0.0.2/32, fd00::2/128\nDNS = 10.0.0.1, corp.example\n\
             MTU = 1380 # comment\nPostUp = iptables -A FORWARD\n\n[Peer]\nPublicKey = {PUB}\n\
             AllowedIPs = 0.0.0.0/0, ::/0\nEndpoint = vpn.example.com:51820\nPersistentKeepalive = 25\n"
        )
    }

    #[test]
    fn parses_wg_quick() {
        let wg = parse(&sample()).unwrap();
        assert_eq!(wg.private_key, KEY);
        assert_eq!(wg.addresses.len(), 2);
        assert_eq!(wg.addresses[0], ("10.0.0.2".parse().unwrap(), 32));
        assert_eq!(wg.dns_servers, vec!["10.0.0.1".parse::<IpAddr>().unwrap()]);
        assert_eq!(wg.dns_search, vec!["corp.example".to_string()]);
        assert_eq!(wg.mtu, Some(1380));
        assert_eq!(wg.peers.len(), 1);
        assert_eq!(wg.peers[0].allowed_ips, vec!["0.0.0.0/0", "::/0"]);
        assert_eq!(wg.peers[0].endpoint.as_deref(), Some("vpn.example.com:51820"));
        assert_eq!(wg.peers[0].keepalive, Some(25));
        assert!(wg.full_tunnel());
        assert_eq!(wg.ignored, vec!["PostUp = iptables -A FORWARD"]);
    }

    #[test]
    fn writes_wg_quick() {
        let wg = parse(&sample()).unwrap();
        let again = parse(&to_conf(&wg)).unwrap();
        assert_eq!(again, WgQuick { ignored: vec![], ..wg });
    }

    #[test]
    fn rejects_broken() {
        assert!(parse("[Interface]\nPrivateKey = nope\n[Peer]\n").is_err());
        assert!(parse(&format!("[Interface]\nPrivateKey = {KEY}\n")).is_err());
        assert!(parse(&format!("[Interface]\nPrivateKey = {KEY}\n[Peer]\nPublicKey = {PUB}\nAllowedIPs = 10.0.0.300/24\n")).is_err());
    }

    #[test]
    fn detects_kind() {
        assert!(looks_like_wireguard(&sample()));
        assert!(!looks_like_wireguard("client\ndev tun\nremote vpn.example.com 1194\n"));
    }

    #[test]
    fn interface_names() {
        assert_eq!(pick_ifname("wg0", "Büro", "wg-", &[]), "wg0");
        assert_eq!(pick_ifname("Büro Berlin", "Büro Berlin", "wg-", &[]), "wg-buro-berlin");
        assert_eq!(pick_ifname("x y", "Ein sehr langer Profilname", "wg-", &[]), "wg-ein-sehr-lan");
        assert_eq!(pick_ifname("wg0", "x", "wg-", &["wg0".into()]), "wg01");
        assert!(valid_ifname(&pick_ifname("a b", "!!!", "", &[])));
    }
}
