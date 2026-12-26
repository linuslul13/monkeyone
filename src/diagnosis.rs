//! Reads the messages of OpenVPN and tells where a connection stands,
//! and in plain words what holds it up.

use crate::lang::tr;
use crate::trf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Step {
    #[default]
    Start,
    Resolving,
    /// First packets are out, nothing has come back yet.
    Contacting,
    /// The server answers, certificates and sign-in are checked.
    Handshake,
    /// Signed in, waiting for address and routes.
    Settings,
    Up,
}

impl Step {
    pub fn text(self) -> &'static str {
        match self {
            Step::Start => tr("Verbindung wird vorbereitet", "Getting ready"),
            Step::Resolving => tr("Adresse wird aufgelöst", "Looking up the address"),
            Step::Contacting => tr("Wartet auf Antwort vom Server", "Waiting for the server to answer"),
            Step::Handshake => tr("Server antwortet, Anmeldung läuft", "Server answers, signing in"),
            Step::Settings => tr("Angemeldet, Einstellungen werden geladen", "Signed in, loading settings"),
            Step::Up => tr("Verbunden", "Connected"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    NoAnswer(String),
    UnknownHost(String),
    Refused(String),
    Unreachable(String),
    Certificate,
    Lost,
    /// WireGuard: packets go out, none come back.
    NoHandshake,
    /// The message as it came.
    Other(String),
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Problem::NoAnswer(server) => trf!("{server} antwortet nicht. Stimmen Adresse und Port, und lässt die Firewall die Verbindung durch?", "{server} doesn’t answer. Are address and port right, and does the firewall let the connection through?"),
            Problem::UnknownHost(host) => trf!("Die Adresse „{host}“ wurde nicht gefunden. Prüfe die Schreibweise und deine Internetverbindung.", "The address “{host}” was not found. Check the spelling and your internet connection."),
            Problem::Refused(server) => trf!("{server} lehnt die Verbindung ab. Läuft der VPN-Server auf diesem Port?", "{server} refuses the connection. Is the VPN server running on this port?"),
            Problem::Unreachable(server) => trf!("{server} ist nicht erreichbar. Prüfe deine Internetverbindung.", "{server} can’t be reached. Check your internet connection."),
            Problem::Certificate => tr("Das Zertifikat des Servers passt nicht zum Profil. Frag nach einem aktuellen Profil.", "The server’s certificate doesn’t match the profile. Ask for an up-to-date profile.").into(),
            Problem::Lost => tr("Die Verbindung zum Server ist abgerissen und wird neu aufgebaut.", "The connection to the server was lost and is being restored.").into(),
            Problem::NoHandshake => tr("Vom WireGuard-Server kommt nichts zurück. Prüfe Adresse, Port und Schlüssel.", "Nothing comes back from the WireGuard server. Check address, port and keys.").into(),
            Problem::Other(message) => message.clone(),
        }
    }
}

/// Progress of one session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Link {
    /// How often the server was contacted since the last time it was connected.
    pub attempt: u32,
    /// "vpn.example.org:1194 (UDP)"
    pub server: String,
    pub step: Step,
    pub problem: Option<Problem>,
}

impl Link {
    /// Take in one message of OpenVPN.
    pub fn read(&mut self, message: &str) {
        let text = message.strip_prefix("[Core] ").unwrap_or(message);
        if text == "Resolving" {
            if self.step == Step::Up {
                self.attempt = 0;
            }
            self.attempt += 1;
            self.step = Step::Resolving;
        } else if let Some(target) = text.strip_prefix("Contacting ") {
            self.server = match target.rsplit_once(" via ") {
                Some((address, protocol)) => format!("{address} ({protocol})"),
                None => target.to_string(),
            };
            self.step = Step::Contacting;
        } else if text.starts_with("SSL Handshake:") || text == "Connecting" {
            self.step = Step::Handshake;
            self.problem = None;
        } else if text == "Retrieving configuration from server" {
            self.step = Step::Settings;
            self.problem = None;
        } else if text.starts_with("Connected: ") {
            self.connected();
        } else if text.starts_with("Server poll timeout") {
            // A certificate or sign-in problem says more than the timeout that follows it.
            if self.problem.is_none() || self.step == Step::Contacting {
                self.problem = Some(Problem::NoAnswer(self.server.clone()));
            }
        } else if let Some(reason) = text.strip_prefix("Session invalidated: ") {
            self.problem = Some(match reason {
                "KEEPALIVE_TIMEOUT" => Problem::Lost,
                "HANDSHAKE_TIMEOUT" | "PRIMARY_EXPIRE" => Problem::NoAnswer(self.server.clone()),
                _ => Problem::Other(reason.to_string()),
            });
        } else if text.contains("certificate verify failed") || text.starts_with("Certificate verification failed") {
            self.problem = Some(Problem::Certificate);
        } else if let Some(reason) = text.strip_prefix("Transport Error: ") {
            self.problem = Some(self.transport_error(reason));
        }
    }

    pub fn connected(&mut self) {
        self.step = Step::Up;
        self.problem = None;
    }

    fn transport_error(&self, reason: &str) -> Problem {
        // The name in quotes is what the profile says.
        let target = reason.split('\'').nth(1).unwrap_or(&self.server).to_string();
        let lower = reason.to_lowercase();
        if lower.contains("resolve error") {
            Problem::UnknownHost(target)
        } else if lower.contains("refused") {
            Problem::Refused(target)
        } else if lower.contains("unreachable") || lower.contains("no route") {
            Problem::Unreachable(target)
        } else if lower.contains("timed out") {
            Problem::NoAnswer(target)
        } else {
            Problem::Other(reason.to_string())
        }
    }
}

/// The message without secrets, for window and log file.
pub fn redact(message: &str) -> String {
    // Session tokens, cookies of a sign-in dialog, one-time addresses for the browser.
    for mark in ["auth-token]", "DYNAMIC_CHALLENGE", "CRV1:", "OPEN_URL:", "WEB_AUTH:", "PROXY_NEED_CREDS"] {
        if let Some(at) = message.find(mark) {
            return format!("{} …", &message[..at + mark.len()]);
        }
    }
    message.strip_prefix("[Core] ").unwrap_or(message).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(lines: &[&str]) -> Link {
        let mut link = Link::default();
        lines.iter().for_each(|l| link.read(l));
        link
    }

    // The messages below are from OpenVPN 3 Linux v27.

    #[test]
    fn silent_server() {
        let mut link = after(&["Resolving", "[Core] Contacting 172.30.0.99:1194 via UDP", "Waiting for server response"]);
        assert_eq!((link.attempt, link.step, link.problem.clone()), (1, Step::Contacting, None));
        link.read("[Core] Server poll timeout, trying next remote entry...");
        link.read("Resolving");
        assert_eq!(link.attempt, 2);
        assert_eq!(link.problem, Some(Problem::NoAnswer("172.30.0.99:1194 (UDP)".into())));
    }

    #[test]
    fn unknown_host_and_closed_port() {
        let link = after(&["Resolving", "[Core] Transport Error: DNS resolve error on 'nix.example.invalid' for UDP session: Host not found (authoritative)"]);
        assert_eq!(link.problem, Some(Problem::UnknownHost("nix.example.invalid".into())));
        let link = after(&["[Core] Transport Error: TCP connect error on '172.30.0.2:9999' (172.30.0.2:9999): Connection refused"]);
        assert_eq!(link.problem, Some(Problem::Refused("172.30.0.2:9999".into())));
    }

    #[test]
    fn wrong_certificate() {
        let link = after(&["Connecting", "[Core] Transport Error: OpenSSLContext::SSL::read_cleartext: BIO_read failed, cap=2640 status=-1: error:0A000086:SSL routines::certificate verify failed"]);
        assert_eq!(link.problem, Some(Problem::Certificate));
    }

    #[test]
    fn success_clears_the_problem() {
        let mut link = after(&["Resolving", "[Core] Server poll timeout, trying next remote entry...", "Resolving", "Connecting", "Connected: 172.30.0.2:1194 (172.30.0.2) via /UDP on tun/10.77.0.2/"]);
        assert_eq!((link.step, link.problem.clone()), (Step::Up, None));
        link.read("[Core] Session invalidated: KEEPALIVE_TIMEOUT");
        link.read("Resolving");
        assert_eq!((link.attempt, link.problem), (1, Some(Problem::Lost)));
    }

    #[test]
    fn secrets_stay_out_of_the_log() {
        assert_eq!(redact("9 [auth-token] [SESS_ID_AbC123]"), "9 [auth-token] …");
        assert_eq!(redact("AUTH_PENDING OPEN_URL:https://login.example.org/?s=geheim"), "AUTH_PENDING OPEN_URL: …");
        assert_eq!(redact("[Core] Session is ACTIVE"), "Session is ACTIVE");
    }
}
