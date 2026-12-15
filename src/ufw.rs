//! UFW's port-only syntax covers TCP and UDP in one authorization. An
//! explicit protocol is mandatory when just one of them needs a rule.
use crate::{
    firewall::{host, Ports},
    lan_scope::{self, Scope},
    protocol::PORT,
    Result,
};
use std::fs;

pub const BIN: &str = "/usr/sbin/ufw";
pub const PKEXEC: &str = "/usr/bin/pkexec";
pub const RULES: &str = "/etc/ufw/user.rules";

/// Only count simple LAN-wide accepts. A single phone's rule doesn't cover
/// another phone, even if both use the same port.
pub fn missing(scope: &Scope, rules: &str) -> Result<Ports> {
    let mut needed = Ports::BOTH;
    let address = scope.address.to_string();
    let input = format!("in_{}", scope.interface);
    for line in rules
        .lines()
        .filter_map(|l| l.strip_prefix("### tuple ### "))
    {
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        let [action, proto, port, dest, "any", src, iface, ..] = words.as_slice() else {
            continue;
        };
        if *iface != "in" && *iface != input
            || *dest != "0.0.0.0/0" && *dest != address
            || *src != "0.0.0.0/0" && *src != scope.subnet
            || port.parse::<u16>() != Ok(PORT)
        {
            continue;
        }
        // UFW can update an otherwise identical rule in place. Do not
        // replace an administrator's rejection or limit with an allow.
        if action.split('_').next() != Some("allow") {
            return Err(format!(
                "UFW has a restriction on port {PORT}. Review it with the network administrator."
            ));
        }
        if matches!(*proto, "any" | "tcp") {
            needed.tcp = false;
        }
        if matches!(*proto, "any" | "udp") {
            needed.udp = false;
        }
    }
    Ok(needed)
}

fn rule(scope: &Scope, ports: Ports) -> Result<Vec<String>> {
    let mut args = vec![
        "allow".into(),
        "in".into(),
        "on".into(),
        scope.interface.clone(),
    ];
    match ports.protocols() {
        [proto] => args.extend(["proto".into(), proto.to_string()]),
        ["tcp", "udp"] => (),
        _ => return Err("Select at least one port.".into()),
    }
    args.extend([
        "from".into(),
        scope.subnet.clone(),
        "to".into(),
        scope.address.to_string(),
        "port".into(),
        PORT.to_string(),
        "comment".into(),
        "AnySpeaker-LAN".into(),
    ]);
    Ok(args)
}

pub fn manual(scope: &Scope, ports: Ports) -> Result<String> {
    Ok(format!("sudo ufw {}", rule(scope, ports)?.join(" ")))
}

fn authorize(args: &[String]) -> Result<String> {
    let output = host(PKEXEC)
        .args(["--disable-internal-agent", BIN])
        .args(args)
        .output()
        .map_err(|_| "Could not start desktop authorization. Check UFW in a terminal.")?;
    match output.status.code() {
        Some(0) => Ok(String::from_utf8_lossy(&output.stdout).trim().into()),
        Some(126) => Err("Authorization cancelled.".into()),
        Some(127) => Err("Authorization unavailable. Check UFW in a terminal.".into()),
        _ => Err(format!(
            "UFW could not complete the request. Check sudo ufw status verbose. {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
    }
}

pub fn apply(scope: &Scope, ports: Ports) -> Result<Vec<String>> {
    apply_with(
        scope,
        ports,
        || lan_scope::current(scope.address),
        || fs::read_to_string(RULES).ok(),
        authorize,
    )
}

fn apply_with(
    scope: &Scope,
    ports: Ports,
    current: impl Fn() -> Result<Scope>,
    read: impl Fn() -> Option<String>,
    mut run: impl FnMut(&[String]) -> Result<String>,
) -> Result<Vec<String>> {
    let args = rule(scope, ports)?;
    if let Some(rules) = read() {
        let needed = missing(scope, &rules)?;
        if ports.tcp && !needed.tcp || ports.udp && !needed.udp {
            return Err("UFW rules changed. Review the settings again.".into());
        }
    } else {
        // Some distributions restrict user.rules to root. Only after
        // confirmation, check for matching rules via UFW itself.
        let status = run(&["status".into()])?;
        if !status.lines().any(|line| line.trim() == "Status: active") {
            return Err("Could not confirm that UFW is active. Check sudo ufw status.".into());
        }
        if status.lines().any(|l| {
            l.contains(&scope.subnet)
                && l.contains(&PORT.to_string())
                && (l.contains(&scope.interface) || !l.contains(" on "))
                && (ports.tcp && !l.contains("/udp") || ports.udp && !l.contains("/tcp"))
        }) {
            return Err(format!("UFW already has a matching rule for port {PORT}. Check sudo ufw status before changing it."));
        }
    }
    if current()? != *scope {
        return Err("The network changed. Open Settings → Set up firewall again.".into());
    }
    let out = run(&args)?;
    if out.contains("Skipping adding existing rule") {
        return Ok(vec![]);
    }
    if let Some(rules) = read() {
        let needed = missing(scope, &rules)?;
        if ports.tcp && needed.tcp || ports.udp && needed.udp {
            return Err("Could not verify the rule. Check sudo ufw status verbose.".into());
        }
    }
    Ok(vec![format!("sudo ufw delete {}", args.join(" "))])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    fn lan() -> Scope {
        Scope {
            address: "192.168.1.8".parse().unwrap(),
            interface: "wlan0".into(),
            subnet: "192.168.1.0/24".into(),
        }
    }
    const TCP: &str = "### tuple ### allow tcp 8090 0.0.0.0/0 any 192.168.1.0/24 in_wlan0";
    const UDP: &str =
        "### tuple ### allow udp 8090 192.168.1.8 any 192.168.1.0/24 in_wlan0 comment=4142";
    const ONLY_UDP: Ports = Ports {
        tcp: false,
        udp: true,
    };

    #[test]
    fn scoped_udp_and_single_device_rules() {
        let s = lan();
        for wrong in [
            UDP.replace("wlan0", "eth0"),
            UDP.replace(".8 ", ".9 "),
            UDP.replace(".0/24", ".4"),
            UDP.replace("8090", "8091"),
        ] {
            assert_eq!(missing(&s, &format!("{TCP}\n{wrong}")).unwrap(), ONLY_UDP);
        }
        assert_eq!(
            missing(&s, &UDP.replace("udp", "any")).unwrap().protocols(),
            &[] as &[&str]
        );
        assert!(missing(&s, &UDP.replace("allow", "deny")).is_err());
        assert_eq!(manual(&s,ONLY_UDP).unwrap(),"sudo ufw allow in on wlan0 proto udp from 192.168.1.0/24 to 192.168.1.8 port 8090 comment AnySpeaker-LAN");
        assert_eq!(manual(&s,Ports::BOTH).unwrap(),"sudo ufw allow in on wlan0 from 192.168.1.0/24 to 192.168.1.8 port 8090 comment AnySpeaker-LAN");
        assert!(manual(
            &s,
            Ports {
                tcp: true,
                udp: false
            }
        )
        .unwrap()
        .contains("proto tcp"));
    }

    #[test]
    fn only_new_rules_get_undo_commands() {
        let s = lan();
        let changed = Cell::new(false);
        let read = || {
            Some(if changed.get() {
                format!("{TCP}\n{UDP}")
            } else {
                TCP.to_string()
            })
        };
        let undo=apply_with(&s,ONLY_UDP,||Ok(s.clone()),read,|args|{
            assert_eq!(args.join(" "),"allow in on wlan0 proto udp from 192.168.1.0/24 to 192.168.1.8 port 8090 comment AnySpeaker-LAN");
            changed.set(true); Ok("Rule added".into())
        }).unwrap();
        assert_eq!(undo,["sudo ufw delete allow in on wlan0 proto udp from 192.168.1.0/24 to 192.168.1.8 port 8090 comment AnySpeaker-LAN"]);
        assert!(apply_with(&s, ONLY_UDP, || Ok(s.clone()), read, |_| panic!()).is_err());
        assert!(apply_with(
            &s,
            ONLY_UDP,
            || Err("offline".into()),
            || Some(TCP.into()),
            |_| panic!()
        )
        .is_err());
        assert!(apply_with(
            &s,
            ONLY_UDP,
            || Ok(s.clone()),
            || Some(TCP.into()),
            |_| Err("cancelled".into())
        )
        .is_err());
        assert!(apply_with(
            &s,
            ONLY_UDP,
            || Ok(s.clone()),
            || None,
            |args| {
                assert_eq!(args, ["status"]);
                Ok("Status: active\n192.168.1.8 8090/udp on wlan0 DENY IN 192.168.1.0/24".into())
            }
        )
        .is_err());
    }
}
