//! Devices that use each other, in words for people.

use evolos_device::{By, Events, Permits, Targets};

pub fn permits(permits: &Permits) -> String {
    if permits.is_empty() {
        return "No other device may use anything here.".into();
    }
    let lines: Vec<_> = permits
        .iter()
        .map(|permit| format!("{}: {}", permit.function, permit.key))
        .collect();
    lines.join("\n")
}

pub fn targets(targets: &Targets) -> String {
    if targets.is_empty() {
        return "The device uses no other one.".into();
    }
    let lines: Vec<_> = targets
        .iter()
        .map(|target| {
            let places: Vec<_> = target.places().map(|place| place.to_string()).collect();
            format!(
                "{}: \"{}\" of the device {} at {}",
                target.name,
                target.function,
                target.key,
                places.join(" or ")
            )
        })
        .collect();
    lines.join("\n")
}

/// The oldest first.
pub fn events(events: &Events) -> String {
    if events.is_empty() {
        return "Nothing happened since the device started.".into();
    }
    let state = |on| if on { "on" } else { "off" };
    let lines: Vec<_> = events
        .iter()
        .map(|event| {
            let by = match event.by {
                By::Start => "the start",
                By::Request => "somebody",
                By::Rule => "its rule",
                By::Neighbor => "another device",
            };
            format!(
                "{} s: {}, desired {} by {by}, reported {}",
                event.time,
                event.output,
                state(event.desired),
                event.reported.map_or("nothing", state)
            )
        })
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use evolos_device::{Event, PublicKey, Target};

    use super::*;

    #[test]
    fn neighbors_and_events_are_readable() {
        let target = Target {
            name: "lamp".try_into().unwrap(),
            key: PublicKey([1; 32]),
            ipv6: Some("fe80::1".parse().unwrap()),
            ipv4: Some("192.168.1.40".parse().unwrap()),
            function: "light".try_into().unwrap(),
            safe: false,
        };
        let key = "01".repeat(32);
        assert_eq!(
            targets(&[target].into_iter().collect()),
            format!("lamp: \"light\" of the device {key} at fe80::1 or 192.168.1.40")
        );
        let event = Event {
            number: 1,
            time: 12,
            output: "lamp".try_into().unwrap(),
            desired: true,
            by: By::Neighbor,
            reported: None,
        };
        assert_eq!(
            events(&[event].into_iter().collect()),
            "12 s: lamp, desired on by another device, reported nothing"
        );
    }
}
