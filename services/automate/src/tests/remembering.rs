//! What was wanted, after a restart, on another EvolOS, and from damaged memory.

use super::*;
use crate::memory::MOST_NOTES;

impl Home {
    /// Automation starts again, or runs on another EvolOS from now on.
    pub(super) fn another(state: Option<&[u8]>, things: &[(&str, Option<bool>)]) -> Home {
        let mut home = Home::empty();
        home.automation.devices_connected(home.time);
        home.tell_all(state, things);
        home
    }

    /// All that device management says on a new channel.
    fn tell_all(&mut self, state: Option<&[u8]>, things: &[(&str, Option<bool>)]) -> Vec<Note> {
        let mut notes = vec![self.tell(ControlEvent::Active(true))];
        if let Some(state) = state {
            notes.push(self.remember(state));
        }
        for (name, on) in things {
            notes.push(self.measure(name, *on));
        }
        notes.push(self.tell(ControlEvent::Complete));
        notes.into_iter().flatten().collect()
    }

    pub(super) fn remember(&mut self, state: &[u8]) -> Option<Note> {
        let mut parts = state.chunks(MAX_TEXT).peekable();
        let mut note = None;
        while let Some(part) = parts.next() {
            assert_eq!(note, None, "only the last part says something");
            note = self.tell(ControlEvent::State {
                data: part.to_vec(),
                last: parts.peek().is_none(),
            });
        }
        note
    }

    /// The only state that was kept since a test looked.
    pub(super) fn kept_once(&mut self) -> Vec<u8> {
        assert_eq!(self.kept.len(), 1, "{:?}", self.kept);
        self.kept.remove(0)
    }
}

/// The light is on because somebody wanted it.
fn light_is_wanted() -> Vec<u8> {
    let mut home = Home::with(&["fan", "light"]);
    home.switch("light", true);
    home.kept.pop().unwrap()
}

#[test]
fn what_was_wanted_is_there_after_a_restart_and_switches_nothing() {
    let state = light_is_wanted();
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    let notes = home.tell_all(Some(&state), &[("fan", OFF), ("light", ON)]);
    let ready = Note::Devices(DevicesState::Active, 2);
    assert_eq!(notes, [Note::Remembers(1, 0), ready]);
    assert_eq!(home.states("light"), (ON, ON, false));
    assert_eq!(home.states("fan"), (None, OFF, false));
    assert!(home.asked.is_empty(), "nobody wants anything now");
    assert!(home.kept.is_empty(), "nothing is new");
}

#[test]
fn a_change_while_evolos_was_off_is_not_from_here() {
    let state = light_is_wanted();
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    let notes = home.tell_all(Some(&state), &[("light", OFF)]);
    assert!(notes.contains(&Note::ChangedElsewhere));
    assert_eq!(home.states("light"), (None, OFF, true));
    assert!(home.asked.is_empty());
    // From now on, nobody wants it any more, also after the next restart.
    let state = home.kept_once();
    let home = Home::another(Some(&state), &[("light", OFF)]);
    assert_eq!(home.states("light"), (None, OFF, false));
}

#[test]
fn a_fault_is_still_one_after_a_restart() {
    let mut home = Home::with(&["light"]);
    let id = home.want(1, "light", true);
    home.tell(ControlEvent::Switched { id, on: false });
    let state = home.kept_once();

    let mut home = Home::another(Some(&state), &[("light", OFF)]);
    assert_eq!(home.states("light"), (ON, OFF, false), "it should be on");
    assert!(home.asked.is_empty() && home.kept.is_empty());
    // It works late. That is worth a note, because another state is a change then.
    home.measure("light", ON);
    let state = home.kept_once();
    let home = Home::another(Some(&state), &[("light", OFF)]);
    assert_eq!(home.states("light"), (None, OFF, true));
}

#[test]
fn an_old_measurement_after_a_restart_is_no_change() {
    let mut home = Home::another(Some(&light_is_wanted()), &[("light", None)]);
    home.tell(old(false, 1));
    assert_eq!(home.states("light"), (ON, OFF, false));
    assert_eq!(home.measure("light", OFF), Some(Note::ChangedElsewhere));
}

#[test]
fn notes_about_things_that_are_gone_go_too() {
    let mut home = Home::with(&["fan", "light"]);
    home.switch("light", true);
    let light = home.kept_once();
    home.switch("fan", true);
    let both = home.kept_once();

    // Nobody names the fan.
    let mut next = Home::another(Some(&both), &[("light", ON)]);
    assert_eq!(next.kept_once(), light);
    next.measure("fan", OFF);
    assert_eq!(next.states("fan"), (None, OFF, false), "it is a new one");

    // It is named as gone before anybody knew it.
    let mut next = Home::empty();
    next.automation.devices_connected(next.time);
    next.tell(ControlEvent::Active(true));
    next.remember(&both);
    next.tell(ControlEvent::Gone(id("fan")));
    next.measure("fan", OFF);
    assert_eq!(next.states("fan"), (None, OFF, false));

    // A person removes the device.
    home.tell(ControlEvent::Gone(id("fan")));
    assert_eq!(home.kept_once(), light);
    // An output that became a contact.
    let mut contact = output("light", ON);
    contact.kind = ThingKind::Contact;
    let mut next = Home::another(Some(&light), &[]);
    next.kept.clear();
    next.automation.devices_connected(next.time);
    next.tell(ControlEvent::Active(true));
    next.remember(&light);
    next.tell(ControlEvent::Thing(contact));
    assert_eq!(next.states("light"), (None, ON, false));
}

#[test]
fn nothing_is_kept_without_a_change() {
    let mut home = Home::with(&["light"]);
    assert!(home.kept.is_empty(), "nobody wanted anything");
    home.switch("light", true);
    home.kept_once();
    home.switch("light", true);
    for on in [ON, None, ON] {
        home.measure("light", on);
    }
    let id = home.want(2, "light", false);
    home.fail(id, ControlProblem::Declined);
    home.tell(ControlEvent::Complete);
    home.connect_chat();
    assert!(home.kept.is_empty());
}

#[test]
fn nothing_is_kept_before_all_things_are_named_or_while_passive() {
    let mut home = Home::with(&["light"]);
    home.switch("light", true);
    let state = home.kept_once();
    // Device management starts again and has saved nothing.
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.measure("light", ON);
    assert!(home.kept.is_empty());
    home.tell(ControlEvent::Complete);
    assert_eq!(home.kept_once(), state);

    // A wish that ends while another EvolOS has the devices already.
    let id = home.want(2, "light", false);
    home.tell(ControlEvent::Active(false));
    home.tell(ControlEvent::Switched { id, on: false });
    let answer = AutomationEvent::Switched { id: 2, on: false };
    assert!(home.heard.contains(&answer), "the chat still hears it");
    assert_eq!(home.states("light").0, None);
    assert!(home.kept.is_empty());
}

#[test]
fn a_passive_evolos_forgets_and_takes_what_the_other_one_kept() {
    let mut home = Home::with(&["fan", "light"]);
    home.switch("fan", true);
    home.measure("fan", OFF);
    home.switch("light", true);
    home.kept.clear();
    home.tell(ControlEvent::Active(false));
    assert_eq!(home.states("light"), (None, ON, false));
    assert_eq!(home.states("fan"), (None, OFF, false));

    // It never says again that this is complete, because it is the same channel.
    let mut other = Home::with(&["fan", "light"]);
    other.switch("fan", false);
    let state = other.kept_once();
    home.tell(ControlEvent::Active(true));
    assert!(
        home.kept.is_empty(),
        "nothing goes before the state is here"
    );
    assert_eq!(home.remember(&state), Some(Note::Remembers(1, 0)));
    assert_eq!(home.states("fan"), (OFF, OFF, false));
    assert_eq!(home.states("light"), (None, ON, false));
    assert!(home.kept.is_empty());

    // The same if there is nothing to take.
    home.tell(ControlEvent::Active(false));
    home.tell(ControlEvent::Active(true));
    assert_eq!(home.states("fan"), (None, OFF, false));
    assert!(home.kept.is_empty() && home.asked.len() == 2);
    // Nobody there knows what this one kept before.
    home.switch("fan", false);
    assert_eq!(home.kept_once(), state);
}

#[test]
fn a_wish_that_ends_with_a_passive_manager_leaves_no_note() {
    let mut home = Home::with(&["light"]);
    home.want(1, "light", true);
    home.tell(ControlEvent::Active(false));
    home.automation.devices_lost(home.time);
    home.go_on();
    let problem = ControlProblem::Unconfirmed;
    let failed = AutomationEvent::Failed { id: 1, problem };
    assert!(home.heard.contains(&failed));
    assert_eq!(home.states("light").0, None);
}

#[test]
fn what_was_kept_replaces_what_is_known() {
    let mut other = Home::with(&["fan", "light"]);
    other.switch("fan", true);
    let state = other.kept_once();
    let mut home = Home::with(&["fan", "light"]);
    home.switch("light", true);
    home.kept.clear();
    home.automation.devices_connected(home.time);
    home.tell_all(Some(&state), &[("fan", ON), ("light", ON)]);
    assert_eq!(home.states("fan"), (ON, ON, false));
    assert_eq!(home.states("light"), (None, ON, false));
    assert!(home.kept.is_empty());
}

#[test]
fn away_ends_wishes_and_keeps_the_notes() {
    let mut home = Home::with(&["fan", "light", "pump"]);
    home.switch("light", true);
    home.kept.clear();
    let old = home.want(2, "fan", true);
    let asked = home.want(3, "pump", true);
    home.tell(ControlEvent::Waiting { id: asked });
    home.heard.clear();
    let missing = Some(Note::Devices(DevicesState::Missing, 3));
    assert_eq!(home.tell(ControlEvent::Away), missing);
    assert_eq!(home.state, Some(DevicesState::Missing));
    let problem = ControlProblem::Unconfirmed;
    for id in [2, 3] {
        assert!(
            home.heard
                .contains(&AutomationEvent::Failed { id, problem })
        );
    }
    assert_eq!(home.states("light"), (ON, None, false));
    assert_eq!(home.states("fan"), (ON, None, false));
    assert_eq!(home.states("pump"), (None, None, false), "nobody agreed");
    assert_eq!(home.refused("light"), ControlProblem::Unreachable);
    assert_eq!(home.tell(ControlEvent::Away), None, "once");
    assert!(home.kept.is_empty(), "nobody is there who could keep it");

    // The same channel, so an old answer could still come.
    let on = true;
    assert_eq!(home.tell(ControlEvent::Switched { id: old, on }), None);
    home.tell_all(None, &[("fan", ON), ("light", OFF), ("pump", OFF)]);
    assert_eq!(home.state, Some(DevicesState::Active));
    assert_eq!(home.states("fan"), (ON, ON, false));
    assert_eq!(home.states("light"), (None, OFF, true));
    home.kept_once();
    assert_eq!(home.asked.len(), 3);
}

#[test]
fn notes_that_nobody_named_yet_survive_a_break() {
    let state = light_is_wanted();
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.remember(&state);
    home.tell(ControlEvent::Away);
    home.tell_all(None, &[("light", ON)]);
    assert_eq!(home.states("light"), (ON, ON, false));
    assert_eq!(home.kept_once(), state);
}

/// Old things make room before all new ones are named, but their notes stay.
#[test]
fn a_full_list_drops_no_notes_too_early() {
    let old: Vec<String> = (0..MAX_THINGS).map(|n| format!("old {n}")).collect();
    let old: Vec<&str> = old.iter().map(String::as_str).collect();
    let mut home = Home::with(&old);
    home.automation.devices_connected(home.time);
    home.tell_all(Some(&light_is_wanted()), &[("fan", OFF), ("light", ON)]);
    assert_eq!(home.names(), ["fan", "light"]);
    assert_eq!(home.states("light"), (ON, ON, false));
}

/// A member that ran Automation may have left nonsense, and the role comes back on
/// the same channel. `Complete` does not come again there.
#[test]
fn notes_about_nothing_go_once_all_things_are_named() {
    let nonsense = |names: &mut dyn Iterator<Item = String>| {
        let mut other = Home::empty();
        let names: Vec<String> = names.collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        other.start_devices(&names, OFF);
        for name in names {
            other.switch(name, true);
        }
        other.kept.pop().unwrap()
    };
    // All of them come before the light.
    let state = nonsense(&mut (0..MOST_NOTES).map(|n| format!("{n:04}")));
    let mut home = Home::with(&["light"]);
    home.tell(ControlEvent::Active(false));
    home.tell(ControlEvent::Active(true));
    assert_eq!(home.remember(&state), Some(Note::Remembers(MOST_NOTES, 0)));
    assert_eq!(home.kept_once(), [1, 0], "the record is clean again");
    home.switch("light", true);
    assert_eq!(home.kept_once(), light_is_wanted());

    // A new thing has nothing to do with an old note.
    let mut home = Home::with(&["light"]);
    home.tell(ControlEvent::Active(false));
    home.tell(ControlEvent::Active(true));
    home.remember(&nonsense(&mut [String::from("fan")].into_iter()));
    assert_eq!(home.measure("fan", OFF), None);
    assert_eq!(home.states("fan"), (None, OFF, false));
}

/// The state that comes back is from before the wish, and nobody changed it since.
#[test]
fn a_wish_in_a_break_is_newer_than_what_was_kept() {
    for (measured, expected) in [
        // It was carried out, so nobody else switched the fan.
        (ON, (ON, ON, false)),
        // It was not.
        (OFF, (ON, OFF, false)),
    ] {
        let mut home = Home::with(&["fan"]);
        home.switch("fan", false);
        let state = home.kept_once();
        home.want(2, "fan", true);
        home.tell(ControlEvent::Away);
        // The line may break again before anything else comes.
        home.tell(ControlEvent::Active(true));
        home.tell(ControlEvent::Away);
        let notes = home.tell_all(Some(&state), &[("fan", measured)]);
        assert!(!notes.contains(&Note::ChangedElsewhere));
        assert_eq!(home.states("fan"), expected);
        assert_eq!(home.asked.len(), 2, "it is not sent again");
        // It is kept now, so the next one knows it too.
        let state = home.kept_once();
        let next = Home::another(Some(&state), &[("fan", measured)]);
        assert_eq!(next.states("fan"), expected);
    }
}

#[test]
fn the_first_wish_in_a_break_is_newer_than_no_note() {
    let state = light_is_wanted();
    let mut home = Home::another(Some(&state), &[("fan", OFF), ("light", ON)]);
    home.want(1, "fan", true);
    home.automation.devices_connected(home.time);
    home.tell_all(Some(&state), &[("fan", ON), ("light", ON)]);
    assert_eq!(home.states("fan"), (ON, ON, false));
    assert_eq!(home.states("light"), (ON, ON, false));
}

/// Automation ran somewhere else during the break, and somebody used it there.
#[test]
fn a_wish_in_a_break_does_not_replace_a_newer_note() {
    let mut home = Home::with(&["fan", "light"]);
    home.want(1, "light", true);
    home.tell(ControlEvent::Away);
    let mut other = Home::with(&["fan", "light"]);
    other.switch("light", false);
    let state = other.kept_once();
    home.tell_all(Some(&state), &[("fan", OFF), ("light", OFF)]);
    assert_eq!(home.states("light"), (OFF, OFF, false));
    assert!(home.kept.is_empty());

    // Another EvolOS had the role, so nothing of before counts.
    home.want(2, "light", true);
    home.tell(ControlEvent::Away);
    home.tell(ControlEvent::Active(false));
    home.tell_all(Some(&state), &[("light", OFF)]);
    assert_eq!(home.states("light"), (OFF, OFF, false));
}

/// Old things make room before all new ones are named. A note about one of them still
/// waits for it.
#[test]
fn a_note_waits_until_its_old_thing_is_named_again() {
    let old: Vec<String> = (0..MAX_THINGS).map(|n| format!("old {n}")).collect();
    let old: Vec<&str> = old.iter().map(String::as_str).collect();
    let mut home = Home::with(&old);
    home.switch("old 7", true);
    let state = home.kept_once();
    // Also if device management has saved nothing.
    for (state, new) in [(Some(state.as_slice()), "new 1"), (None, "new 2")] {
        home.automation.devices_connected(home.time);
        home.tell_all(state, &[(new, OFF), ("old 7", ON)]);
        assert_eq!(home.names(), [new, "old 7"]);
        assert_eq!(home.states("old 7"), (ON, ON, false));
        // Full again for the next round.
        for name in &old {
            home.measure(name, if *name == "old 7" { ON } else { OFF });
        }
    }

    // It is gone before it was named again.
    home.automation.devices_connected(home.time);
    home.tell(ControlEvent::Active(true));
    home.measure("newer", OFF);
    home.tell(ControlEvent::Gone(id("old 7")));
    home.measure("old 7", OFF);
    assert_eq!(home.states("old 7"), (None, OFF, false));
}

#[test]
fn a_note_waits_for_the_new_kind_of_its_thing() {
    let state = light_is_wanted();
    let old: Vec<String> = (1..MAX_THINGS).map(|n| format!("old {n}")).collect();
    let old: Vec<&str> = old.iter().map(String::as_str).collect();
    // Also if the old thing had to make room for the fan.
    for old in [&[][..], &old] {
        let mut home = Home::with(old);
        let mut contact = output("light", OFF);
        contact.kind = ThingKind::Contact;
        home.tell(ControlEvent::Thing(contact));
        home.tell(ControlEvent::Away);
        home.tell_all(Some(&state), &[("fan", OFF), ("light", ON)]);
        assert_eq!(home.states("light"), (ON, ON, false));
        assert!(home.kept.is_empty());
    }
}

#[test]
fn half_a_state_is_forgotten() {
    let state = light_is_wanted();
    let half = |home: &mut Home| {
        let data = state[..state.len() / 2].to_vec();
        let part = ControlEvent::State { data, last: false };
        assert_eq!(home.tell(part), None);
    };
    for end in [ControlEvent::Away, ControlEvent::Active(false)] {
        let mut home = Home::with(&["light"]);
        half(&mut home);
        home.tell(end);
        home.tell_all(Some(&state), &[("light", ON)]);
        assert_eq!(home.states("light"), (ON, ON, false));
    }
    // It is no state either as long as the rest is missing.
    let mut home = Home::with(&["light"]);
    half(&mut home);
    home.switch("light", false);
    assert_eq!(home.states("light"), (OFF, OFF, false));
    assert!(home.kept.is_empty());
}

#[test]
fn a_passive_evolos_takes_no_state() {
    let state = light_is_wanted();
    let mut home = Home::with(&["light"]);
    assert_eq!(
        home.tell(ControlEvent::Away),
        Some(Note::Devices(DevicesState::Missing, 1))
    );
    assert_eq!(home.remember(&state), None);
    home.tell(ControlEvent::Active(false));
    assert_eq!(home.remember(&state), None);
    assert_eq!(home.states("light").0, None);
}

#[test]
fn damaged_notes_count_as_none() {
    let good = light_is_wanted();
    let cut = &good[..good.len() - 1];
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    let notes = home.tell_all(Some(cut), &[("light", ON)]);
    assert_eq!(notes[0], Note::CannotRemember);
    assert_eq!(home.states("light"), (None, ON, false));
    assert!(home.kept.is_empty(), "there is nothing to keep yet");
    home.switch("light", true);
    assert_eq!(home.kept_once(), good);
}

#[test]
fn notes_of_another_version_are_never_written_over() {
    let mut foreign = light_is_wanted();
    foreign[0] = STATE_FORM + 1;
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    let notes = home.tell_all(Some(&foreign), &[("light", OFF)]);
    assert_eq!(notes[0], Note::CannotRemember);
    home.switch("light", true);
    assert_eq!(home.states("light"), (ON, ON, false), "all else works");
    assert!(home.kept.is_empty());
    assert_eq!(home.unreadable(), [true], "a person can start over");

    // Another EvolOS had the devices meanwhile, and its version is ours.
    home.tell(ControlEvent::Active(false));
    home.tell(ControlEvent::Active(true));
    home.remember(&light_is_wanted());
    home.switch("light", false);
    home.kept_once();
    assert_eq!(home.unreadable().last(), Some(&false));
}

/// The stick was slow, so all things were named already, and a person has switched
/// one of them. Nobody can have noted something newer than that.
#[test]
fn a_late_state_adds_to_what_was_wanted_since() {
    let mut both = Home::with(&["fan", "light"]);
    both.switch("fan", true);
    both.switch("light", true);
    let state = both.kept.pop().unwrap();
    let mut home = Home::with(&["fan", "light"]);
    home.measure("light", ON);
    home.switch("fan", false);
    home.kept.clear();
    assert_eq!(home.remember(&state), Some(Note::Remembers(2, 0)));
    assert_eq!(home.states("light"), (ON, ON, false));
    assert_eq!(home.states("fan"), (OFF, OFF, false), "not from elsewhere");
    let state = home.kept_once();
    let next = Home::another(Some(&state), &[("fan", OFF), ("light", ON)]);
    assert_eq!(next.states("light"), (ON, ON, false));
    assert_eq!(next.states("fan"), (OFF, OFF, false));
    assert_eq!(home.asked.len(), 1);
}

/// Device management says that there are no notes of another version any more.
#[test]
fn after_an_empty_state_notes_are_kept_again() {
    let mut home = Home::empty();
    home.automation.devices_connected(home.time);
    home.tell_all(Some(&[STATE_FORM + 1]), &[("light", OFF)]);
    home.switch("light", true);
    assert!(home.kept.is_empty());
    let (data, last) = (Vec::new(), true);
    home.tell(ControlEvent::State { data, last });
    assert_eq!(home.states("light"), (ON, ON, false));
    assert_eq!(home.kept_once(), light_is_wanted());
}

#[test]
fn only_so_many_notes_are_kept() {
    let names: Vec<String> = (0..MOST_NOTES + 5).map(|n| format!("{n:04}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut home = Home::with(&names);
    for name in &names {
        home.switch(name, true);
    }
    assert_eq!(home.kept.len(), MOST_NOTES, "the others change nothing");
    let state = home.kept.pop().unwrap();
    let things: Vec<_> = names.iter().map(|name| (*name, ON)).collect();
    let home = Home::another(Some(&state), &things);
    assert_eq!(home.states(names[MOST_NOTES - 1]), (ON, ON, false));
    assert_eq!(home.states(names[MOST_NOTES]), (None, ON, false));
}

/// A cut between two parts would make one state of two halves.
#[test]
fn a_state_leaves_as_a_whole() {
    let names: Vec<String> = (0..100).map(|n| format!("{n:04}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut home = Home::with(&names);
    for name in &names {
        home.switch(name, true);
    }
    let asked = AutomationRequest::Switch {
        id: 1,
        thing: id("0000"),
        on: false,
    };
    home.measure("0001", OFF);
    home.kept.clear();
    let (automation, now) = (&mut home.automation, home.time);
    automation.devices(ControlEvent::Thing(output("0002", OFF)), now);
    let mut parts = 0;
    loop {
        let request = automation.next_for_devices();
        let Some(ControlRequest::Keep { data, last, .. }) = request else {
            panic!("{request:?}");
        };
        // Whatever happens, the rest comes first.
        if parts == 0 {
            automation.chat(asked.clone(), now);
        }
        parts += 1;
        assert!(data.len() <= MAX_TEXT);
        assert_eq!(automation.is_keeping(), !last);
        if last {
            break;
        }
    }
    assert!(parts > 1);
    let next = automation.next_for_devices();
    assert!(matches!(next, Some(ControlRequest::Switch { .. })));

    // On a new channel, the rest of an old one makes no sense.
    automation.devices(ControlEvent::Thing(output("0003", OFF)), now);
    automation.next_for_devices();
    assert!(automation.is_keeping());
    automation.devices_lost(now);
    assert!(!automation.is_keeping());
    assert_eq!(automation.next_for_devices(), None);
}

/// Whatever happens, Automation asks for no switch by itself, and whoever takes over
/// knows the same as the one before.
#[test]
fn another_evolos_always_knows_the_same() {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut random = |limit: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) % limit
    };
    let names = ["fan", "light", "pump"];
    for _ in 0..300 {
        let mut home = Home::with(&names);
        let mut wishes = 0;
        for _ in 0..40 {
            let name = names[random(3) as usize];
            let on = random(2) == 0;
            match random(5) {
                0 => home.switch(name, on),
                1 => {
                    let id = home.want(1, name, on);
                    home.fail(id, ControlProblem::Unconfirmed);
                }
                2 => {
                    home.measure(name, Some(on));
                    continue;
                }
                3 => {
                    home.measure(name, None);
                    continue;
                }
                _ => {
                    home.tell(ControlEvent::Gone(id(name)));
                    home.measure(name, Some(on));
                    continue;
                }
            }
            wishes += 1;
        }
        assert_eq!(home.asked.len(), wishes);
        let things = names.map(|name| (name, home.states(name).1));
        let next = Home::another(home.kept.last().map(Vec::as_slice), &things);
        for name in names {
            assert_eq!(next.states(name).0, home.states(name).0);
        }
        assert!(next.asked.is_empty() && next.kept.is_empty());
    }
}
