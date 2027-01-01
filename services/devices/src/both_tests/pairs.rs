//! Two people do something with the same device, and neither has seen what the other one did.

use evolos_protocol::Updates;

use crate::tests::output;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Tag,
    Allow,
    Say,
    Describe,
    Rename,
    Folders,
    Switch,
    Updates,
    Read,
}

use Kind::*;

const ALL: [Kind; 9] = [
    Tag, Allow, Say, Describe, Rename, Folders, Switch, Updates, Read,
];

impl Kind {
    /// Whether it writes down something new about the device.
    fn edits(self) -> bool {
        matches!(self, Tag | Allow | Say | Describe | Rename)
    }

    /// Whether it replaces what its screen showed, or a person agreed to that.
    fn relies(self) -> bool {
        matches!(self, Tag | Allow | Say | Describe | Switch)
    }

    fn request(self, people: &mut People) -> DevicesRequest {
        let device = people.thing(0);
        match self {
            Tag => people.tag(device),
            Allow => DevicesRequest::Allow {
                device,
                rights: Rights::ALL,
            },
            Say => {
                let about = people.next_mark('S');
                // So a person has to agree to a switch.
                let harm = Harm::Possible;
                DevicesRequest::Say {
                    device,
                    function: "light".into(),
                    said: Said { about, harm },
                }
            }
            Describe => DevicesRequest::Describe {
                id: 0,
                device,
                functions: vec![output("light", 8)],
            },
            Rename => people.rename(device),
            Folders => people.folders(),
            Switch => people.switch(0, true),
            Updates => DevicesRequest::Updates {
                device,
                updates: Updates::Manual,
            },
            Read => people.read(0),
        }
    }
}

impl Person {
    /// Why something was not done.
    fn problems(&self) -> Vec<DeviceProblem> {
        let same = self.without_id.values();
        let mut all: Vec<_> = same.flat_map(|same| same.problems.clone()).collect();
        for click in self.clicks.values() {
            if let Some(DevicesEvent::Failed { problem, .. }) = &click.answer {
                all.push(problem.clone());
            }
        }
        all
    }
}

/// Whoever is second and replaces the work of the first one reads that. Everything else is
/// done, and once they saw it, their second try as well.
#[test]
fn two_people_do_everything_with_one_device_in_the_same_moment() {
    let mut people = People::new(3, 0);
    for (first, second) in [(0, 1), (1, 2), (2, 1)] {
        for one in ALL {
            for two in ALL {
                let who = format!("{first} {one:?}, {second} {two:?}");
                // What the second one says takes a while, and everything else arrives.
                people.home.stands = Some(second);
                let request = two.request(&mut people);
                people.click(second, request);
                let request = one.request(&mut people);
                people.click(first, request);
                people.pass(1);
                people.home.stands = None;
                people.pass(2);
                assert!(people.is_quiet(), "{who}");
                assert_eq!(people.all[first].problems(), [], "{who}");
                let replaces = one.edits() && two.relies() || (one, two) == (Folders, Folders);
                let problems = people.all[second].problems();
                match replaces {
                    true => assert_eq!(problems, [DeviceProblem::ChangedMeanwhile], "{who}"),
                    false => assert_eq!(problems, [], "{who}"),
                }
                people.check();

                let request = two.request(&mut people);
                people.click(second, request);
                people.pass(2);
                assert!(people.is_quiet(), "{who}");
                assert_eq!(people.all[second].problems(), [], "{who}");
                people.check();
            }
        }
    }
}

/// A new name goes into the list and to the device. In the end, both have the same one.
#[test]
fn two_people_name_one_device_in_the_same_moment() {
    let mut people = People::new(3, 0);
    for (first, second) in [(0, 1), (1, 0), (1, 2)] {
        for steps in 0..12 {
            for bytes in [30, 200] {
                people.home.wire = Wire::ByHand;
                let device = people.thing(0);
                people.rename_both(first, device);
                for _ in 0..steps {
                    people.step(bytes);
                }
                people.rename_both(second, device);
                for _ in 0..30 {
                    people.step(bytes);
                }
                people.settle();
                let shown = &people.all[0].screen.list.devices[&device.0];
                let names = (first, second, steps);
                assert_eq!(people.names[&0], shown.info.name, "{names:?}");
            }
        }
    }
}
