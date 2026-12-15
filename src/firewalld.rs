//! Let firewalld authorize each operation through its own system service.
use crate::{firewall::host, lan_scope, lan_scope::Scope, protocol::PORT, Result};

type Run<'a> = dyn FnMut(&[&str]) -> Result<String> + 'a;

fn run(args: &[&str]) -> Result<String> {
    let output = host("/usr/bin/firewall-cmd")
        .args(args)
        .output()
        .map_err(|e| format!("Could not run firewall-cmd. {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reply = stdout.trim();
    if output.status.success() {
        // A racing add can exit successfully with an ALREADY_ENABLED warning.
        if stderr.contains("ALREADY_ENABLED") || reply.contains("ALREADY_ENABLED") {
            return Ok("already present".into());
        }
        return Ok(reply.into());
    }
    // Authorization or service failures must never be mistaken for missing rules.
    if output.status.code() == Some(1)
        && args
            .last()
            .is_some_and(|a| a.starts_with("--query-rich-rule="))
        && reply == "no"
        && stderr.trim().is_empty()
    {
        return Ok("no".into());
    }
    Err(format!(
        "firewalld could not complete the request. {}",
        stderr.trim()
    ))
}

pub fn zone(interface: &str) -> Result<String> {
    checked_zone(interface, &mut run)
}

fn checked_zone(interface: &str, cmd: &mut Run<'_>) -> Result<String> {
    let name = cmd(&[&format!("--get-zone-of-interface={interface}")])?;
    let default = cmd(&["--get-default-zone"])?;
    let advice = "Assign this trusted connection its own non-default firewalld zone in network settings, or configure access manually.";
    let valid = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    };
    if !valid(&name) || !valid(&default) {
        return Err(format!("No dedicated firewalld zone was found. {advice}"));
    }
    // The default zone can also receive traffic from unassigned interfaces.
    if name == default {
        return Err(format!(
            "This interface uses the default firewalld zone. {advice}"
        ));
    }
    let zone = format!("--zone={name}");
    let permanent = cmd(&["--permanent", &zone, "--list-interfaces"])?;
    // NetworkManager may own the live binding instead of the permanent file.
    if cmd(&[&zone, "--list-interfaces"])? != interface
        || (!permanent.is_empty() && permanent != interface)
        || !cmd(&[&zone, "--list-sources"])?.is_empty()
        || !cmd(&["--permanent", &zone, "--list-sources"])?.is_empty()
    {
        return Err(format!(
            "The firewalld zone is shared or has other bindings. {advice}"
        ));
    }
    Ok(name)
}

pub fn apply(scope: &Scope, zone: &str, protocols: &[&str]) -> Result<Vec<String>> {
    install(scope, zone, protocols, &mut run, || {
        lan_scope::current(scope.address)
    })
}

fn ensure_rule(
    cmd: &mut Run<'_>,
    args: &[&str],
    rule: &str,
    validate: impl Fn(&mut Run<'_>) -> Result<()>,
    undo: &mut Vec<String>,
) -> Result<()> {
    let invoke = |cmd: &mut Run<'_>, action: &str| {
        let arg = format!("--{action}-rich-rule={rule}");
        let mut call = args.to_vec();
        call.push(&arg);
        cmd(&call)
    };
    match invoke(cmd, "query")?.as_str() {
        "yes" => return Ok(()),
        "no" => (),
        _ => return Err("Could not confirm the existing rule.".into()),
    }
    // The previous authorization prompt may have stayed open across a network change.
    validate(cmd)?;
    if invoke(cmd, "add")? != "already present" {
        undo.push(format!(
            "sudo firewall-cmd {} --remove-rich-rule='{rule}'",
            args.join(" ")
        ));
    }
    if invoke(cmd, "query")? != "yes" {
        return Err("Could not verify the added rule.".into());
    }
    Ok(())
}

fn install(
    scope: &Scope,
    zone: &str,
    protocols: &[&str],
    cmd: &mut Run<'_>,
    current: impl Fn() -> Result<Scope>,
) -> Result<Vec<String>> {
    if protocols.is_empty() || protocols.iter().any(|p| !matches!(*p, "tcp" | "udp")) {
        return Err("Choose TCP or UDP.".into());
    }
    let validate = |cmd: &mut Run<'_>| -> Result<()> {
        if checked_zone(&scope.interface, cmd)? != zone || current()? != *scope {
            return Err(
                "The network or firewalld zone changed. Review the connection again.".into(),
            );
        }
        Ok(())
    };
    validate(cmd)?;
    let mut undo = Vec::new();
    let zone_arg = format!("--zone={zone}");
    for protocol in protocols {
        let rule = format!(
            r#"rule family="ipv4" source address="{}" destination address="{}" port port="{PORT}" protocol="{protocol}" accept"#,
            scope.subnet, scope.address
        );
        for permanent in [false, true] {
            let mut args = vec![zone_arg.as_str()];
            if permanent {
                args.push("--permanent");
            }
            if let Err(error) = ensure_rule(cmd, &args, &rule, validate, &mut undo) {
                let when = if permanent { "after restart" } else { "now" };
                let mut reason = format!("Could not confirm {protocol} access {when}. {error}");
                if !undo.is_empty() {
                    reason.push_str("\n\nTo undo changes made so far, run\n");
                    reason.push_str(&undo.join("\n"));
                }
                return Err(reason);
            }
        }
    }
    Ok(undo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scope() -> Scope {
        Scope {
            interface: "wlan0".into(),
            subnet: "192.168.3.64/26".into(),
            address: "192.168.3.66".parse().unwrap(),
        }
    }

    fn zone_info(args: &[&str]) -> Result<String> {
        Ok(match args {
            ["--get-zone-of-interface=wlan0"] => "home",
            ["--get-default-zone"] => "public",
            ["--zone=home", "--list-interfaces"] => "wlan0",
            ["--permanent", "--zone=home", "--list-interfaces" | "--list-sources"]
            | ["--zone=home", "--list-sources"] => "",
            _ => panic!("Unexpected command {args:?}"),
        }
        .into())
    }

    #[test]
    fn rejects_shared_default_and_changed_networks_before_any_write() {
        for (option, value) in [
            ("--get-zone-of-interface=wlan0", "no zone"),
            ("--get-zone-of-interface=wlan0", "home;echo"),
            ("--get-default-zone", "home"),
            ("--list-interfaces", "wlan0 eth0"),
            ("--list-sources", "10.0.0.0/8"),
        ] {
            let mut cmd = |args: &[&str]| {
                if args.contains(&option) {
                    Ok(value.into())
                } else {
                    zone_info(args)
                }
            };
            assert!(checked_zone("wlan0", &mut cmd).is_err());
        }
        let changed = || {
            Ok(Scope {
                interface: "eth0".into(),
                ..scope()
            })
        };
        assert!(install(&scope(), "home", &["udp"], &mut zone_info, changed).is_err());
        assert!(install(&scope(), "office", &["tcp"], &mut zone_info, || Ok(scope())).is_err());
        assert!(install(&scope(), "home", &["all"], &mut zone_info, || Ok(scope())).is_err());
    }

    #[test]
    fn missing_or_unverified_access_never_reports_success() {
        for (changed, expected_writes) in [(true, 0), (false, 1)] {
            let mut queried = false;
            let mut writes = 0;
            let mut cmd = |args: &[&str]| {
                let option = args.last().unwrap();
                if option.starts_with("--query-rich-rule=") {
                    queried = true;
                    return Ok("no".into());
                }
                if option.starts_with("--add-rich-rule=") {
                    writes += 1;
                    return Ok("success".into());
                }
                if queried && changed && *option == "--list-interfaces" {
                    return Ok("eth0".into());
                }
                zone_info(args)
            };
            let error = install(&scope(), "home", &["udp"], &mut cmd, || Ok(scope())).unwrap_err();
            assert_eq!(writes, expected_writes);
            assert_eq!(error.contains("sudo firewall-cmd"), !changed);
        }
    }

    #[test]
    fn independently_checks_live_and_saved_rules_and_reports_partial_success() {
        for fail in [false, true] {
            let mut calls = vec![];
            let mut replies = [
                "yes",
                "no",
                "success",
                "yes",
                "no",
                "success",
                "yes",
                "no",
                "already present",
                "yes",
            ]
            .into_iter();
            let mut cmd = |args: &[&str]| {
                if !args.last().unwrap().contains("-rich-rule=") {
                    return zone_info(args);
                }
                calls.push(args.join(" "));
                if fail && calls.len() == 6 {
                    return Err("Denied".into());
                }
                Ok(replies.next().unwrap().into())
            };
            let result = install(&scope(), "home", &["tcp", "udp"], &mut cmd, || Ok(scope()));
            let tcp = r#"rule family="ipv4" source address="192.168.3.64/26" destination address="192.168.3.66" port port="8090" protocol="tcp" accept"#;
            let udp = tcp.replace("tcp", "udp");
            let undo =
                format!("sudo firewall-cmd --zone=home --permanent --remove-rich-rule='{tcp}'");
            assert_eq!(
                calls[2],
                format!("--zone=home --permanent --add-rich-rule={tcp}")
            );
            assert_eq!(calls[5], format!("--zone=home --add-rich-rule={udp}"));
            if fail {
                let detail = result.unwrap_err();
                assert!(detail.contains("Denied") && detail.ends_with(&undo));
                assert_eq!(calls.len(), 6);
            } else {
                assert_eq!(calls.len(), 10);
                assert_eq!(
                    result.unwrap(),
                    [
                        undo,
                        format!("sudo firewall-cmd --zone=home --remove-rich-rule='{udp}'")
                    ]
                );
            }
        }
    }
}
