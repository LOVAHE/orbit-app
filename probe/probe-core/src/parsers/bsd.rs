use crate::frame::RawFrame;
use crate::model::{Availability, AvailabilityState, Capabilities};

pub fn is_bsd(frame: &RawFrame) -> bool {
    frame
        .sections
        .get("uname")
        .and_then(|u| u.split_whitespace().next())
        .map(|os| os.ends_with("BSD") || os == "DragonFly")
        .unwrap_or(false)
}

fn set(caps: &mut Capabilities, key: &str, state: AvailabilityState, reason: &str) {
    caps.availability.insert(key.to_string(), Availability { state, reason: reason.to_string(), fix: None });
}

pub fn adjust_caps(frame: &RawFrame, caps: &mut Capabilities) {
    if !is_bsd(frame) {
        return;
    }
    set(caps, "cpu.usage", AvailabilityState::Available, "kern.cp_times sysctl readable");
    set(caps, "mem.info", AvailabilityState::Available, "vm.stats sysctls readable");
    match caps.access.get("/var/log/messages").map(String::as_str) {
        Some("readable") => set(caps, "system.journal", AvailabilityState::Available, "/var/log/messages readable"),
        Some("denied") => set(caps, "system.journal", AvailabilityState::NeedsRoot, "/var/log/messages is readable by root only; kernel messages are shown when allowed."),
        _ => set(caps, "system.journal", AvailabilityState::Absent, "No system log file found."),
    }
    if caps.commands.contains_key("jls") && !caps.commands.contains_key("podman") {
        set(caps, "containers", AvailabilityState::Available, "Jails are listed with jls.");
    }
}
