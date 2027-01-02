//! Views of the rooms, from what a person keeps until after a restart.

use evolos_protocol::{MAX_ROOM_VIEWS, RoomPart};

use super::{nets::kitchen, *};

fn lamps() -> RoomView {
    RoomView {
        net: 1,
        only: [RoomPart::Lamps, RoomPart::Room("Kitchen".into())].into(),
        without: [RoomPart::Thing(id("pump"))].into(),
        larger: 1,
        ..RoomView::default()
    }
}

impl Home {
    fn save_view(&mut self, id: u32, number: Option<u32>, view: &RoomView) -> Option<Note> {
        let view = view.clone();
        self.ask(AutomationRequest::SaveView { id, number, view })
    }

    fn remove_view(&mut self, id: u32, number: u32) -> Option<Note> {
        self.ask(AutomationRequest::RemoveView { id, number })
    }

    /// A person kept it, and it is saved.
    fn keep_view(&mut self, view: &RoomView) -> u32 {
        assert_eq!(self.save_view(70, None, view), None);
        assert!(matches!(self.save(true), Some(Note::Views(_))));
        assert_eq!(self.answers().last(), Some(&(70, true)));
        *self.views.keys().last().unwrap()
    }
}

#[test]
fn a_view_counts_once_it_is_saved_and_is_there_after_a_restart() {
    quiet_and_busy(|| {
        let mut home = Home::with(&["light"]);
        home.switch("light", true);
        assert_eq!(home.kept.pop().unwrap()[0], 1);
        assert_eq!(home.save_view(1, None, &lamps()), None);
        let state = home.kept_once();
        assert_eq!(state[0], FORM_WITHOUT_PLACES);
        assert!(home.answers().is_empty() && home.views.is_empty());
        assert_eq!(home.save(true), Some(Note::Views(1)));
        assert_eq!(home.answers(), [(1, true)]);
        assert_eq!(home.views, BTreeMap::from([(1, lamps())]));
        home.connect_chat();
        assert_eq!(home.views[&1], lamps());

        let mut home = Home::restart(Some(&state), &["light"]);
        assert_eq!(home.views[&1], lamps());
        let hall = RoomView {
            name: "Hall".into(),
            ..lamps()
        };
        home.save_view(2, Some(1), &hall);
        home.save(true);
        assert_eq!(home.views, BTreeMap::from([(1, hall)]));
        home.remove_view(3, 1);
        home.save(true);
        assert!(home.views.is_empty());
        let state = home.kept.pop().unwrap();

        // It does not come back, and no number comes twice.
        let mut home = Home::restart(Some(&state), &["light"]);
        assert!(home.views.is_empty());
        home.save_view(4, Some(1), &lamps());
        assert_eq!(home.answers(), [(4, false)]);
        assert_eq!(home.keep_view(&lamps()), 2);
    });
}

/// Whoever never kept one has a state that an EvolOS without views can read.
#[test]
fn a_state_without_views_stays_as_it_was() {
    let mut home = Home::with(&["light"]);
    home.make_net(&kitchen());
    let state = home.kept.pop().unwrap();
    assert_eq!(state[0], FORM_WITHOUT_VIEWS);
    let home = Home::restart(Some(&state), &["light"]);
    assert_eq!((home.nets.len(), home.views.len()), (2, 0));
}

#[test]
fn a_view_goes_with_its_net() {
    quiet_and_busy(|| {
        let mut home = Home::with(&["light"]);
        let net = home.make_net(&kitchen());
        home.keep_view(&lamps());
        home.keep_view(&RoomView { net, ..lamps() });
        home.ask(AutomationRequest::RemoveNet { id: 1, number: net });
        home.save(true);
        assert_eq!(home.views.keys().collect::<Vec<_>>(), [&1]);
        let state = home.kept.pop().unwrap();
        let home = Home::restart(Some(&state), &["light"]);
        assert_eq!(home.views.keys().collect::<Vec<_>>(), [&1]);
    });
}

#[test]
fn a_view_without_sense_gets_a_no() {
    let mut home = Home::with(&["light"]);
    let no = Some(Note::ViewNotSaved);
    let other_net = RoomView { net: 2, ..lamps() };
    let named = RoomView {
        name: " ".into(),
        ..lamps()
    };
    assert_eq!(home.save_view(1, None, &other_net), no);
    assert_eq!(home.save_view(2, None, &named), no);
    assert_eq!(home.save_view(3, Some(1), &lamps()), no);
    assert_eq!(home.remove_view(4, 1), no);
    assert!(home.kept.is_empty());
    home.save_view(5, None, &lamps());
    assert_eq!(home.save(false), no, "the stick is full");
    let all = (1..=5).map(|asked| (asked, false));
    assert_eq!(home.answers(), all.collect::<Vec<_>>());
    assert!(home.views.is_empty());
    home.tell(ControlEvent::Active(false));
    assert_eq!(
        home.save_view(6, None, &lamps()),
        no,
        "another one keeps them"
    );
}

#[test]
fn a_flood_of_views_has_an_end() {
    let mut home = Home::with(&["light"]);
    for asked in 0..100 {
        home.save_view(asked, None, &lamps());
        if asked % 7 == 0 {
            home.save(true);
        }
    }
    home.save(true);
    assert_eq!(home.views.len(), MAX_ROOM_VIEWS);
    let yes = home.answers().iter().filter(|(_, is_yes)| *is_yes).count();
    assert_eq!((home.answers().len(), yes), (100, MAX_ROOM_VIEWS));
    let state = home.kept.last().unwrap().clone();
    let home = Home::restart(Some(&state), &["light"]);
    assert_eq!(home.views.len(), MAX_ROOM_VIEWS);
}

/// Saved on sticks and sent to other EvolOS, so these bytes never change.
#[test]
fn a_saved_view_keeps_its_form() {
    let mut home = Home::with(&["light"]);
    home.keep_view(&lamps());
    let state = home.kept.pop().unwrap();
    // The net 1, and neither plans nor a time zone.
    let mut data = b"\x05\x00\x00\x00\x00\x01\x01\x03All\x01\x00\x00\x01\x00\x00\x00\x00".to_vec();
    // The view 1 of the net 1.
    data.extend(b"\x01\x01\x00\x01\x02\x00\x06\x07Kitchen\x01\x08");
    data.extend([7; 16]);
    data.extend(b"\x04pump\x01\x01");
    assert_eq!(state, data);

    let is_damaged = |state: &[u8]| {
        let mut home = Home::empty();
        home.automation.devices_connected(home.time);
        home.tell(ControlEvent::Active(true));
        home.remember(state) == Some(Note::CannotRemember)
    };
    for end in 1..data.len() {
        assert!(is_damaged(&data[..end]), "{end}");
    }
    let count = data.len();
    data[count - 1] = 0;
    assert!(is_damaged(&data), "its number was never given");
}
