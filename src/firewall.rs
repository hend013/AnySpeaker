//! Desktop-only firewall setup. Discovery never asks for privileges. The phone
//! cannot supply a command, a network, a port, or permission to change a rule.
use crate::{
    firewalld,
    lan_scope::{self, Scope},
    maintenance,
    protocol::PORT,
    ufw, Result,
};
use std::{
    fs,
    net::{Ipv4Addr, SocketAddrV4},
    path::Path,
    process::{Command, Stdio},
};

pub fn host(program: &str) -> Command {
    let mut cmd = Command::new(program);
    maintenance::host_environment(|name, value| {
        if let Some(value) = value {
            cmd.env(name, value);
        } else {
            cmd.env_remove(name);
        }
    });
    cmd.env_remove("APPDIR")
        .env_remove("APPIMAGE")
        .env("LC_ALL", "C")
        .stdin(Stdio::null());
    cmd
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    Ufw,
    Firewalld(String),
    Manual(&'static str),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub scope: Scope,
    pub mode: Mode,
    pub ports: Ports,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ports {
    pub tcp: bool,
    pub udp: bool,
}

impl Ports {
    pub const BOTH: Self = Self {
        tcp: true,
        udp: true,
    };
    pub fn protocols(self) -> &'static [&'static str] {
        match (self.tcp, self.udp) {
            (true, true) => &["tcp", "udp"],
            (true, false) => &["tcp"],
            (false, true) => &["udp"],
            _ => &[],
        }
    }
}

fn active(program: &str, args: &[&str]) -> bool {
    Path::new(program).is_file()
        && host(program)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

fn ufw_active() -> bool {
    Path::new(ufw::BIN).is_file()
        && fs::read_to_string("/etc/ufw/ufw.conf")
            .is_ok_and(|s| s.lines().any(|l| l.trim() == "ENABLED=yes"))
        && active(
            "/usr/bin/systemctl",
            &["is-active", "--quiet", "ufw.service"],
        )
}

fn scope(address: SocketAddrV4) -> Result<Scope> {
    if address.port() != PORT {
        return Err("Open the current pairing link.".into());
    }
    lan_scope::current(*address.ip())
}

pub fn inspect(address: SocketAddrV4) -> Result<Plan> {
    let scope = scope(address)?;
    let mut ports = Ports::BOTH;
    let mode = if crate::is_flatpak() {
        Mode::Manual("Flatpak can’t access the host firewall.")
    } else {
        match (ufw_active(), active("/usr/bin/firewall-cmd", &["--state"])) {
            (true,true) => return Err("Both UFW and firewalld appear active. Check with your network administrator before changing access.".into()),
            (true,false) => {
                if let Ok(rules) = fs::read_to_string(ufw::RULES) {
                    ports = ufw::missing(&scope, &rules)?;
                }
                if Path::new(ufw::PKEXEC).is_file() { Mode::Ufw }
                else { Mode::Manual("UFW is active. Desktop authorization is unavailable.") }
            },
            (false,true) => Mode::Firewalld(firewalld::zone(&scope.interface)?),
            (false,false) => return Err("No supported active firewall detected. If pairing or WebRTC fails, check the PC’s firewall and Wi-Fi isolation.".into()),
        }
    };
    Ok(Plan { scope, mode, ports })
}

impl Plan {
    pub fn apply(&self, selected: Ports) -> Result<Vec<String>> {
        self.apply_with(
            selected,
            || inspect(SocketAddrV4::new(self.scope.address, PORT)),
            |protocols| match &self.mode {
                Mode::Ufw => ufw::apply(&self.scope, selected),
                Mode::Firewalld(zone) => firewalld::apply(&self.scope, zone, protocols),
                Mode::Manual(_) => Err("Use the host firewall settings.".into()),
            },
        )
    }

    fn apply_with(
        &self,
        selected: Ports,
        refresh: impl FnOnce() -> Result<Plan>,
        change: impl FnOnce(&[&str]) -> Result<Vec<String>>,
    ) -> Result<Vec<String>> {
        if matches!(self.mode, Mode::Manual(_))
            || selected.protocols().is_empty()
            || selected.tcp && !self.ports.tcp
            || selected.udp && !self.ports.udp
        {
            return Err("Select a port that needs access.".into());
        }
        if refresh()? != *self {
            return Err(
                "Network or firewall settings changed. Review the new settings and retry.".into(),
            );
        }
        change(selected.protocols())
    }
}

// Advisory only. A saved rule does not prove end-to-end reachability. No
// privilege requests, network probes or external services on launch.
pub fn pairing_hint(address: SocketAddrV4) -> Option<String> {
    if crate::is_flatpak() || !ufw_active() {
        return None;
    }
    let scope = scope(address).ok()?;
    let defaults = fs::read_to_string("/etc/default/ufw").ok()?;
    if !defaults.lines().any(|l| {
        matches!(
            l.trim(),
            "DEFAULT_INPUT_POLICY=\"DROP\"" | "DEFAULT_INPUT_POLICY=\"REJECT\""
        )
    }) {
        return None;
    }
    let Ok(rules) = fs::read_to_string(ufw::RULES) else {
        return Some(format!(
            "UFW is active. Check port {PORT} if pairing or WebRTC fails."
        ));
    };
    match ufw::missing(&scope, &rules) {
        Ok(Ports {
            tcp: false,
            udp: false,
        }) => None,
        Ok(Ports {
            tcp: true,
            udp: true,
        }) => Some(format!("UFW may block pairing and WebRTC on port {PORT}.")),
        Ok(Ports { tcp: true, .. }) => Some(format!("UFW may block pairing on TCP {PORT}.")),
        Ok(_) => Some(format!(
            "UFW may block WebRTC on UDP {PORT} for new devices."
        )),
        Err(_) => Some(format!("Review UFW restrictions for port {PORT}.")),
    }
}

// Only a recent, matching packet drop is evidence of a block. A timeout,
// absent journal permissions or an empty result must remain inconclusive.
pub fn blocked(address: SocketAddrV4, peer: Ipv4Addr) -> bool {
    if crate::is_flatpak() || !peer.is_private() {
        return false;
    }
    let Ok(scope) = scope(address) else {
        return false;
    };
    let result = host("/usr/bin/journalctl")
        .args([
            "-k",
            "-q",
            "--no-pager",
            "-o",
            "cat",
            "--since=-6s",
            "--lines=32",
            &format!(r"--grep=^\[UFW BLOCK\] .*PROTO=UDP .*DPT={PORT}\b"),
        ])
        .output();
    result.is_ok_and(|out| {
        out.status.success() && matching_drop(&String::from_utf8_lossy(&out.stdout), &scope, peer)
    })
}

fn matching_drop(text: &str, scope: &Scope, peer: Ipv4Addr) -> bool {
    let required = [
        format!("IN={}", scope.interface),
        format!("SRC={peer}"),
        format!("DST={}", scope.address),
        "PROTO=UDP".into(),
        format!("DPT={PORT}"),
    ];
    text.lines().any(|line| {
        line.starts_with("[UFW BLOCK] ")
            && required
                .iter()
                .all(|field| line.split_ascii_whitespace().any(|word| word == field))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan() -> Plan {
        Plan {
            scope: Scope {
                address: "192.168.1.8".parse().unwrap(),
                interface: "wlan0".into(),
                subnet: "192.168.1.0/24".into(),
            },
            mode: Mode::Ufw,
            ports: Ports::BOTH,
        }
    }

    #[test]
    fn recheck_before_change() {
        let p = plan();
        let mut changed = p.clone();
        changed.scope.interface = "eth0".into();
        let mut other = p.clone();
        other.mode = Mode::Firewalld("home".into());
        let mut existing = p.clone();
        existing.ports.tcp = false;
        for next in [changed, other, existing] {
            assert!(p
                .apply_with(Ports::BOTH, || Ok(next), |_| panic!())
                .is_err());
        }
        let mut manual = p.clone();
        manual.mode = Mode::Manual("Flatpak");
        assert!(manual
            .apply_with(Ports::BOTH, || panic!(), |_| panic!())
            .is_err());
        assert!(p
            .apply_with(
                Ports {
                    tcp: false,
                    udp: false
                },
                || panic!(),
                |_| panic!()
            )
            .is_err());
        p.apply_with(
            Ports {
                tcp: false,
                udp: true,
            },
            || Ok(p.clone()),
            |args| {
                assert_eq!(args, &["udp"]);
                Ok(vec![])
            },
        )
        .unwrap();
    }

    #[test]
    fn only_matching_firewall_drops_confirm_a_block() {
        let s = plan().scope;
        let peer = "192.168.1.4".parse().unwrap();
        let line = "[UFW BLOCK] IN=wlan0 OUT= SRC=192.168.1.4 DST=192.168.1.8 PROTO=UDP SPT=123 DPT=8090 LEN=116";
        assert!(matching_drop(line, &s, peer));
        for (a, b) in [
            ("BLOCK", "ALLOW"),
            ("wlan0", "wlan1"),
            (".4 ", ".41 "),
            (".8 ", ".7 "),
            ("UDP", "TCP"),
            ("8090", "80901"),
        ] {
            assert!(!matching_drop(&line.replace(a, b), &s, peer))
        }
    }
}
