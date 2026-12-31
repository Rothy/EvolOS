//! A person agrees once more, after a device got lost or did not get there.

use super::*;

impl World {
    /// Whether EvolOS reaches devices that join it from now on.
    fn reach(&mut self, network: &str, is_reached: bool) {
        self.networks.get_mut(network).unwrap().is_reached = is_reached;
    }

    /// The first one of three was told and is lost.
    fn with_a_lost_one() -> (World, usize) {
        let mut world = World::new(3);
        world.reach("New", false);
        world.press_all();
        world.until_the_end();
        world.reach("New", true);
        let lost = world.told[0];
        assert_eq!(world.state(lost), MoveState::Away);
        (world, lost)
    }

    /// It is in its old Wi-Fi again, and EvolOS reaches it there.
    fn come_home(&mut self, number: usize) {
        let thing = &mut self.home.things[number];
        join_old(&mut thing.device, number);
        thing.address = places(&addresses(1, number))[1];
        thing.is_on = true;
        self.radios[number].turn = thing.device.node.network().0;
    }
}

/// Nobody can tell it anything, so the move does not wait for it. The page still says that
/// it is lost, and what helps.
#[test]
fn a_lost_device_stays_lost_after_one_more_yes() {
    let (mut world, lost) = World::with_a_lost_one();
    world.press_all();
    assert_eq!(world.state(lost), MoveState::Away);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.counts()), (3, (2, 3)));
    assert_eq!(world.state(lost), MoveState::Away);
    world.assert_quiet();
}

/// It still tries because of the move before the stop.
#[test]
fn a_device_from_before_a_stop_gets_lost_as_well() {
    let mut world = World::new(3);
    world.reach("New", false);
    world.press_all();
    world.until(|world| world.told.len() == 1);
    let lost = world.told[0];
    world.home.chat(DevicesRequest::StopMoving);
    world.press_all();
    world.until(|world| world.state(lost) != MoveState::Tries);
    assert_eq!(world.state(lost), MoveState::Away);
    world.reach("New", true);
    assert_eq!(world.until_the_end(), MoveEnd::Done);
    assert_eq!((world.told.len(), world.counts()), (3, (2, 3)));
    assert_eq!(world.state(lost), MoveState::Away);
}

/// The person agreed to it, so it has its turn. Without one more yes, nobody tells it again.
#[test]
fn a_lost_device_that_comes_back_moves_only_after_one_more_yes() {
    for is_asked in [false, true] {
        let (mut world, lost) = World::with_a_lost_one();
        let off = (0..3).find(|number| *number != lost).unwrap();
        world.home.pull_out(off);
        world.seconds(30);
        let mut named = world.keys();
        named.retain(|key| is_asked || *key != world.key(lost));
        assert_eq!(world.press("New", &named), None);
        world.until(|world| world.moving().is_some_and(|it| it.step == MoveStep::Waits));
        world.come_home(lost);
        world.seconds(120);
        assert_eq!(world.is_in(lost, "New"), is_asked);
        let unknown = MoveState::NotMoved(DeviceProblem::Unconfirmed);
        let state = if is_asked { MoveState::Still } else { unknown };
        assert_eq!(world.state(lost), state);
        assert_eq!(world.told.len(), if is_asked { 3 } else { 2 });
    }
}

#[test]
fn a_yes_for_a_lost_device_alone_says_that_it_is_not_reached() {
    let (mut world, lost) = World::with_a_lost_one();
    let key = world.key(lost);
    assert_eq!(world.press("New", &[key]), None);
    world.seconds(1);
    assert_eq!(world.end(), Some(MoveEnd::Unreachable));
    assert_eq!(world.state(lost), MoveState::Away);
}

/// Two are the most that one move loses after its proof, however often a person agrees.
#[test]
fn one_more_yes_forgets_no_lost_device() {
    let mut world = World::new(8);
    world.press_all();
    world.until(|world| world.counts().0 == 1);
    world.reach("New", false);
    world.until(|world| world.told.len() == 2 && world.is_in(world.told[1], "New"));
    world.reach("New", true);
    let one = world.told[1];
    world.until(|world| world.state(one) == MoveState::Away);
    world.press_all();
    let there = world.counts().0;
    world.until(|world| world.counts().0 == there + 2);
    world.reach("New", false);
    let end = world.until_the_end();
    let two = *world.told.last().unwrap();
    assert_eq!(end, MoveEnd::Lost(world.key(two)));
    let is_lost = |number: &usize| world.state(*number) == MoveState::Away;
    let lost: Vec<usize> = (0..8).filter(is_lost).collect();
    assert_eq!(
        lost,
        BTreeSet::from([one, two]).into_iter().collect::<Vec<_>>()
    );
}

/// It says nothing about a Wi-Fi in which the device never tried to be.
#[test]
fn a_failure_ends_with_its_rule() {
    for (problem, change) in [
        (NetworkProblem::NotFound, 0),
        (NetworkProblem::Password, 1),
        (NetworkProblem::NotFound, 2),
    ] {
        let mut world = World::new(1);
        world.rule("Room: Garage", Some("Third"));
        world.radios[0].trouble = Some(problem);
        world.press_all();
        world.until_the_end();
        assert_eq!(world.state(0), MoveState::Failed(problem));
        match change {
            0 => world.tag(0, "Room: Garage"),
            1 => world.rule("", Some("Third")),
            _ => world.rule("", None),
        }
        world.seconds(1);
        assert_eq!(world.state(0), MoveState::Still, "{change}");
    }
}
