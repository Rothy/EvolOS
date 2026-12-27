use super::*;

const TODAY: u64 = 20_811 * DAY;

fn new(name: &str) -> NewView {
    NewView {
        name: name.into(),
        icon: String::new(),
        entry: None,
        text: format!("{{{name}}}"),
    }
}

fn connected() -> Views {
    let mut views = Views::default();
    views.connected();
    views.event(ViewsEvent::AllSent);
    views
}

fn names(views: &Views, wall: u64) -> Vec<&str> {
    let sorted = views.sorted(Some(wall)).into_iter();
    sorted.map(|view| &view.name[..]).collect()
}

/// Everything that the storage would send after a restart.
fn as_events(requests: Vec<ViewsRequest>) -> Vec<ViewsEvent> {
    let events = requests.into_iter().map(|request| {
        let ViewsRequest::Save { place, data, last } = request;
        ViewsEvent::Content { place, data, last }
    });
    events.collect()
}

fn content(place: u8, data: &[u8]) -> ViewsEvent {
    ViewsEvent::Content {
        place,
        data: data.into(),
        last: true,
    }
}

fn places(requests: &[ViewsRequest]) -> Vec<u8> {
    let places = requests.iter().filter_map(|request| {
        let ViewsRequest::Save { place, last, .. } = request;
        last.then_some(*place)
    });
    places.collect()
}

#[test]
fn what_is_used_most_comes_first() {
    let mut views = Views::default();
    let old = views.keep(new("Old"), None, Some(TODAY - 40 * DAY));
    (0..5).for_each(|_| views.opened(old, Some(TODAY - 30 * DAY)));
    let often = views.keep(new("Often"), None, Some(TODAY - 29 * DAY));
    views.opened(often, Some(TODAY - DAY));
    views.keep(new("Today"), None, Some(TODAY));
    assert_eq!(names(&views, TODAY), ["Often", "Today", "Old"]);
    views.opened(old, None);
    assert_eq!(names(&views, TODAY)[1], "Old", "without a clock it is now");
    assert_eq!(views.get(old).unwrap().opened, [(20_811, 1)]);
}

#[test]
fn a_view_comes_back_after_a_restart() {
    let mut views = connected();
    assert_eq!(views.take_requests(), []);
    let mut long = new("Long");
    long.text = "x".repeat(3 * MAX_TEXT);
    views.keep(long, None, Some(TODAY));
    views.keep(new("Short"), None, Some(TODAY + 1));
    let requests = views.take_requests();
    assert!(requests.len() > 4);
    assert_eq!(places(&requests), [0, 1]);
    assert_eq!(views.take_requests(), [], "once is enough");

    let mut again = Views::default();
    again.connected();
    for event in as_events(requests) {
        assert!(!again.event(event));
    }
    again.event(ViewsEvent::AllSent);
    assert_eq!(names(&again, TODAY), ["Short", "Long"]);
    assert_eq!(again.take_requests(), []);
    let long = again.called("long").unwrap();
    assert_eq!(again.get(long).unwrap().text.len(), 3 * MAX_TEXT);
}

#[test]
fn what_was_opened_before_the_stick_was_there_is_saved_later() {
    let mut views = Views::default();
    views.keep(new("Early"), None, Some(TODAY));
    assert_eq!(views.take_requests(), []);
    views.connected();
    let setup = "evolos view 1\nname EvolOS Setup\nlast 5\nopened 20810:2\n\n";
    views.event(content(3, setup.as_bytes()));
    views.event(content(0, b"evolos view 9\nshape round\n\n"));
    assert_eq!(views.take_requests(), [], "a place may still be taken");
    views.event(ViewsEvent::AllSent);
    assert_eq!(names(&views, TODAY), ["Early"]);
    assert_eq!(places(&views.take_requests()), [1]);
    for number in 1..MAX_VIEWS - 1 {
        views.keep(new(&format!("V{number}")), None, Some(TODAY));
    }
    let requests = views.take_requests();
    assert!(
        places(&requests).contains(&3),
        "Setup needs no place any more"
    );
    assert!(!places(&requests).contains(&0));
    assert_eq!(names(&views, TODAY).len(), MAX_VIEWS - 1);
}

#[test]
fn a_restarted_storage_changes_nothing() {
    let mut views = connected();
    let id = views.keep(new("Notes"), None, Some(TODAY));
    let saved = as_events(views.take_requests());
    views.opened(id, Some(TODAY));
    views.connected();
    saved.iter().for_each(|event| {
        views.event(event.clone());
    });
    views.event(ViewsEvent::AllSent);
    assert_eq!(views.get(id).unwrap().opened, [(20_811, 2)]);
    let saved = as_events(views.take_requests());
    views.connected();
    saved.iter().for_each(|event| {
        views.event(event.clone());
    });
    assert_eq!(views.get(id).unwrap().opened, [(20_811, 2)]);

    // Another stick holds another view there.
    let other = "evolos view 1\nname Other\nlast 5\nopened\n\n{}";
    views.event(content(0, other.as_bytes()));
    assert_eq!(views.get(id), None);
    assert_eq!(names(&views, TODAY), ["Other"]);
}

#[test]
fn a_new_version_takes_the_place_of_the_old_one() {
    let mut views = connected();
    let first = views.keep(new("Solitaire"), None, Some(TODAY));
    views.take_requests();
    let mut better = new("solitaire");
    better.text = "better".into();
    assert_eq!(views.keep(better, Some(first), Some(TODAY)), first);
    assert_eq!(places(&views.take_requests()), [0]);
    assert_eq!(names(&views, TODAY), ["solitaire"]);

    let mut other = new("Solitaire");
    other.text = "other".into();
    let other = views.keep(other, None, Some(TODAY + 1));
    assert_eq!(views.get(other).unwrap().name, "Solitaire 2");
    let mut ready = new("Timer");
    ready.entry = Some("timer".into());
    let timer = views.keep(ready, None, Some(TODAY));
    let mut ready = new("Tea");
    ready.entry = Some("timer".into());
    assert_eq!(views.keep(ready, None, Some(TODAY)), timer);
    assert_eq!(views.get(timer).unwrap().name, "Tea");
    assert_eq!(views.keep(new(""), None, Some(TODAY)), timer + 1);
    assert_eq!(views.get(timer + 1).unwrap().name, "View");
}

#[test]
fn the_least_used_makes_room() {
    let mut views = connected();
    for number in 0..MAX_VIEWS {
        views.keep(new(&format!("V{number}")), None, Some(TODAY));
    }
    let second = views.named("v2").unwrap();
    let first = views.named("v1").unwrap();
    views.opened(first, Some(TODAY));
    let zero = views.named("v0").unwrap();
    views.opened(zero, Some(TODAY - 9 * DAY));
    let before = views.take_requests();
    assert_eq!(places(&before).len(), MAX_VIEWS);
    views.opened(second, Some(TODAY - 8 * DAY));
    let third = views.named("v3").unwrap();
    assert!(views.get(third).is_some());
    views.keep(new("One more"), None, Some(TODAY));
    assert_eq!(views.sorted(None).len(), MAX_VIEWS);
    assert_eq!(views.get(third), None);
    assert!(views.get(zero).is_some() && views.get(second).is_some());
    let requests = views.take_requests();
    assert_eq!(
        places(&requests).len(),
        2,
        "the old place holds the new view"
    );
}

#[test]
fn what_the_stick_cannot_hold_stays_until_the_pc_is_off() {
    let mut views = connected();
    let mut large = new("Large");
    large.text = "x".repeat(MAX_VIEW);
    let id = views.keep(large, None, Some(TODAY));
    assert_eq!(views.take_requests(), []);
    assert_eq!(views.take_too_large().as_deref(), Some("Large"));
    assert_eq!(views.take_too_large(), None);
    assert!(views.get(id).is_some());
    assert!(views.event(ViewsEvent::Saving(Saving::Fails)));
    assert!(!views.event(ViewsEvent::Saving(Saving::Fails)));
    assert!(!views.event(ViewsEvent::Saving(Saving::Done)));
    for _ in 0..200 {
        views.event(ViewsEvent::Content {
            place: 1,
            data: vec![b'x'; MAX_TEXT],
            last: false,
        });
    }
    assert!(views.arriving.len() <= MAX_VIEW);
}
