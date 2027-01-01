//! What other managers get from the one that keeps the list, and what becomes of what their
//! people want there. The others are played by hand, so they can also do what no EvolOS does.

use alloc::{collections::BTreeMap, format, vec};
use core::time::Duration;
use evolos_device::{Access, Password, PublicKey, Rights};
use evolos_fake_device::FakeDevice;
use evolos_protocol::{
    DeskState, FIRST_ACCEPTED, Harm, Introduction, MAX_DEVICES, Said, Tag, WifiName, move_devices,
};
use evolos_unit::Part;

use super::{
    bytes_tests::{events, requests},
    *,
};
use crate::{
    desk_tests::FakeLines,
    devices::Watcher,
    managers_tests::{Home, device},
    tests::output,
};

const NONE: Rights = Rights {
    observe: false,
    control: false,
    develop: false,
};

/// Another manager. It checks what it gets as a chat would.
struct Far {
    key: PublicKey,
    line: u32,
    stream: u32,
    number: u32,
    /// How many events of this line its chat took.
    taken: u32,
    /// Its chat did not take these yet.
    waiting: VecDeque<DevicesEvent>,
    /// Its chat takes everything at once.
    reads: bool,
    /// Every event since the last [`ToDesk::Open`].
    events: Vec<DevicesEvent>,
    /// The device whose block is not complete yet, and what came of it.
    block: Option<(PublicKey, Vec<DevicesEvent>)>,
    devices: BTreeMap<[u8; 32], Vec<DevicesEvent>>,
    took: Vec<(u32, Taken)>,
    completes: usize,
    heres: usize,
}

impl Far {
    fn new(at: usize) -> Far {
        Far {
            key: device(1000 + at),
            line: FIRST_ACCEPTED + at as u32,
            stream: 0,
            number: 0,
            taken: 0,
            waiting: VecDeque::new(),
            reads: true,
            events: Vec::new(),
            block: None,
            devices: BTreeMap::new(),
            took: Vec::new(),
            completes: 0,
            heres: 0,
        }
    }

    fn hear(&mut self, data: &[u8]) {
        match FromDesk::read(data).expect("a message") {
            FromDesk::Here { form } => {
                assert_eq!(form, FORM);
                self.heres += 1;
            }
            FromDesk::Event { stream, event, .. } => {
                assert_ne!(carry(&event), Carry::Local, "{event:?}");
                assert_eq!(stream, self.stream);
                self.waiting.push_back(*event);
                assert!(self.waiting.len() <= usize::from(ON_WAY));
            }
            FromDesk::Took { number, result, .. } => self.took.push((number, result)),
            FromDesk::Complete { stream } => {
                assert_eq!(stream, self.stream);
                self.completes += 1;
            }
        }
    }

    /// Its chat takes the next event.
    fn take(&mut self) {
        let event = self.waiting.pop_front().expect("an event");
        self.taken += 1;
        self.events.push(event.clone());
        let mut block = self.block.take();
        match &event {
            DevicesEvent::Device(info) => {
                assert!(block.is_none(), "one block in another one");
                self.block = Some((info.key, vec![event]));
                return;
            }
            DevicesEvent::Removed(key) => {
                self.devices.remove(&key.0);
            }
            DevicesEvent::Function { .. }
            | DevicesEvent::Changed { .. }
            | DevicesEvent::DeviceWifi(_) => {
                let (key, all) = block.as_mut().expect("the device first");
                let DevicesEvent::Device(info) = &all[0] else {
                    unreachable!();
                };
                let functions = usize::from(info.functions);
                let is_next = match &event {
                    DevicesEvent::Function { device, index, .. } => {
                        device == key && usize::from(*index) == all.len() - 1
                    }
                    DevicesEvent::Changed { device, .. } => {
                        device == key && all.len() == functions + 1
                    }
                    DevicesEvent::DeviceWifi(wifi) => wifi.device == *key && all.len() > functions,
                    _ => false,
                };
                assert!(is_next, "{event:?}");
                all.push(event.clone());
                if let DevicesEvent::DeviceWifi(_) = event {
                    let (key, all) = block.take().unwrap();
                    self.devices.insert(key.0, all);
                }
                self.block = block;
                return;
            }
            _ => {}
        }
        assert!(block.is_none(), "{event:?} in the block of a device");
    }

    fn count(&self, is_it: impl Fn(&DevicesEvent) -> bool) -> usize {
        self.events.iter().filter(|event| is_it(event)).count()
    }

    fn has(&self, event: &DevicesEvent) -> bool {
        self.count(|one| one == event) == 1
    }
}

/// The first PC keeps the list.
struct Desks {
    home: Home,
    fars: Vec<Far>,
}

impl Desks {
    /// Each of the others has a chat that shows everything.
    fn new(home: Home, count: usize) -> Desks {
        let mut desks = Desks::silent(home, count);
        for at in 0..count {
            desks.open(at);
        }
        desks.settle();
        for at in 0..count {
            assert_eq!((desks.fars[at].heres, desks.fars[at].completes), (1, 1));
            desks.assert_same(at);
        }
        desks.home.pcs[0].events.clear();
        desks
    }

    fn silent(home: Home, count: usize) -> Desks {
        let fars: Vec<Far> = (0..count).map(Far::new).collect();
        let mut desks = Desks { home, fars };
        desks.home.pcs[0].center.fake_desk = Some(FakeLines::default());
        desks.set_ways();
        desks.settle();
        desks
    }

    fn with_things(things: usize, count: usize) -> Desks {
        Desks::new(Home::with_pcs_and_things(1, things, false), count)
    }

    /// With this many functions on each of the devices that nobody reaches.
    fn with_devices(devices: usize, functions: usize, count: usize) -> Desks {
        Desks::new(with_functions(devices, functions), count)
    }

    fn set_ways(&mut self) {
        let ways = self.fars.iter().map(|far| (far.key, far.line)).collect();
        let fake = self.home.pcs[0].center.fake_desk.as_mut();
        fake.unwrap().ways = ways;
    }

    fn devices(&self) -> &Devices {
        &self.home.pcs[0].center.devices
    }

    fn desk(&self) -> &Desk {
        &self.home.pcs[0].center.desk
    }

    fn kept(&self, at: usize) -> usize {
        let mut visits = self.desk().visits.iter();
        let visit = visits.find(|visit| visit.who == self.fars[at].key);
        visit.expect("a visit").kept()
    }

    fn thing(&self, at: usize) -> PublicKey {
        self.home.things[at].0.key()
    }

    fn deliver(&mut self) -> bool {
        let fake = self.home.pcs[0].center.fake_desk.as_mut().unwrap();
        let said = core::mem::take(&mut fake.said);
        let is_new = !said.is_empty();
        for (to, data) in said {
            let far = self.fars.iter_mut().find(|far| far.key == to);
            far.expect("somebody").hear(&data);
        }
        is_new
    }

    fn say(&mut self, at: usize, message: &ToDesk) {
        let data = postcard::to_allocvec(message).unwrap();
        self.say_bytes(at, &data);
    }

    fn say_bytes(&mut self, at: usize, data: &[u8]) {
        let (from, line) = (self.fars[at].key, self.fars[at].line);
        let now = self.home.now;
        let effects = self.home.pcs[0].center.hear_desk(from, line, data, now);
        self.home.follow(0, effects);
        self.deliver();
    }

    fn open(&mut self, at: usize) {
        let far = &mut self.fars[at];
        far.stream += 1;
        let done = far.waiting.len() as u8;
        far.taken += u32::from(done);
        far.waiting.clear();
        far.events.clear();
        far.devices.clear();
        far.block = None;
        let stream = far.stream;
        self.say(at, &ToDesk::Open { stream });
        self.say(at, &ToDesk::Heard { count: done });
    }

    fn go_on(&mut self) -> bool {
        let now = self.home.now;
        let effects = self.home.pcs[0].center.go_on_desk(now);
        self.home.follow(0, effects);
        self.deliver()
    }

    fn take(&mut self, at: usize, count: usize) {
        for _ in 0..count {
            self.fars[at].take();
        }
        let count = count as u8;
        self.say(at, &ToDesk::Heard { count });
    }

    /// Until nobody has anything to say. Returns how many turns that took.
    fn settle(&mut self) -> usize {
        for turn in 0..10_000 {
            let mut is_new = self.go_on();
            for at in 0..self.fars.len() {
                let count = self.fars[at].waiting.len();
                if self.fars[at].reads && count > 0 {
                    self.take(at, count);
                    is_new = true;
                }
            }
            if !is_new {
                assert_eq!(self.desk().deadline(), None, "it never sleeps");
                return turn;
            }
        }
        panic!("it never ends");
    }

    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.home.pass(1);
            self.deliver();
            self.settle();
        }
    }

    /// A person clicks after their chat took so many events of this line. The answer is in
    /// the same step.
    fn ask_after(&mut self, at: usize, seen: u32, request: DevicesRequest) -> Taken {
        let far = &mut self.fars[at];
        far.number += 1;
        let (stream, number) = (far.stream, far.number);
        self.say(
            at,
            &ToDesk::Ask {
                stream,
                number,
                seen,
                request,
            },
        );
        let took = core::mem::take(&mut self.fars[at].took);
        let [(of, result)] = &took[..] else {
            panic!("{took:?}");
        };
        assert_eq!(*of, number);
        result.clone()
    }

    fn ask(&mut self, at: usize, request: DevicesRequest) -> Taken {
        self.ask_after(at, self.fars[at].taken, request)
    }

    fn assert_same(&self, at: usize) {
        let devices = &self.devices().all;
        let there = &self.fars[at].devices;
        assert_eq!(there.len(), devices.len());
        for device in devices {
            let mut block = device.show();
            block.push(DevicesEvent::DeviceWifi(device.wifi_now()));
            assert_eq!(there.get(&device.key.0), Some(&block));
        }
    }
}

fn with_functions(devices: usize, functions: usize) -> Home {
    let mut home = Home::with_unit(1, devices);
    let all: Vec<Function> = (0..functions)
        .map(|at| output(&format!("light {at}"), at as u8))
        .collect();
    for at in 0..devices {
        home.pcs[0].center.devices.know(device(at), &all, "");
    }
    home
}

fn tag(device: PublicKey, value: &str) -> DevicesRequest {
    let tags = vec![Tag {
        group: None,
        value: value.into(),
    }];
    DevicesRequest::Tag { device, tags }
}

fn rename(device: PublicKey, name: &str) -> DevicesRequest {
    let name = name.into();
    DevicesRequest::Rename { device, name }
}

fn read(id: u32, device: PublicKey) -> DevicesRequest {
    let function = "light".into();
    DevicesRequest::Read {
        id,
        device,
        function,
    }
}

fn switch(id: u32, device: PublicKey, on: bool) -> DevicesRequest {
    DevicesRequest::Switch {
        id,
        device,
        function: "light".into(),
        on,
        agreed: true,
    }
}

fn say(device: PublicKey, harm: Harm) -> DevicesRequest {
    let about = String::new();
    DevicesRequest::Say {
        device,
        function: "light".into(),
        said: Said { about, harm },
    }
}

fn no(problem: DeviceProblem) -> Taken {
    Taken::No(problem)
}

/// 500 devices change each minute, and one manager takes nothing.
#[test]
fn a_manager_that_takes_nothing_costs_nothing_and_holds_up_nobody() {
    let round = |desks: &mut Desks, number: usize| {
        for at in 0..MAX_DEVICES {
            let request = rename(device(at), &format!("Lamp {at} at {number}"));
            desks.home.ask(0, request);
        }
        desks.settle()
    };
    let home = || with_functions(MAX_DEVICES, 1);
    let mut alone = Desks::new(home(), 1);
    let turns = round(&mut alone, 0);

    let mut desks = Desks::new(home(), 2);
    desks.fars[0].reads = false;
    let mut most = 0;
    for minute in 0..60 {
        desks.home.now += Duration::from_secs(60);
        assert_eq!(round(&mut desks, minute), turns);
        desks.assert_same(1);
        most = most.max(desks.kept(0));
        assert_eq!(desks.fars[0].waiting.len(), usize::from(ON_WAY));
    }
    // Each device once as old and once as edited, and the rest of one block.
    assert!(most <= 2 * MAX_DEVICES + 3, "{most}");
    desks.fars[0].reads = true;
    desks.settle();
    desks.assert_same(0);
}

/// The block of a device is longer than what may be on its way, and everything changes at
/// each place in it.
#[test]
fn a_block_is_never_cut_or_mixed() {
    for first in 0..=usize::from(ON_WAY) {
        let mut desks = Desks::with_devices(3, MAX_FUNCTIONS, 1);
        desks.fars[0].reads = false;
        desks.home.ask(0, rename(device(0), "Begin"));
        desks.go_on();
        assert_eq!(desks.fars[0].waiting.len(), usize::from(ON_WAY));
        desks.take(0, first);
        for turn in 0..70 {
            let which = device(turn % 3);
            desks.home.ask(0, rename(which, &format!("Lamp {turn}")));
            if turn % 5 == 0 {
                desks
                    .home
                    .ask(0, DevicesRequest::Folders(vec!["Room".into()]));
            }
            desks.go_on();
            if !desks.fars[0].waiting.is_empty() {
                desks.take(0, 1);
            }
        }
        desks.fars[0].reads = true;
        desks.settle();
        desks.assert_same(0);
    }
}

#[test]
fn the_beginning_ends_while_a_device_changes_all_the_time() {
    let mut desks = Desks::silent(with_functions(30, 2), 1);
    desks.fars[0].reads = false;
    desks.open(0);
    for turn in 0..40 {
        // The first ones would always be first.
        for at in 0..5 {
            desks
                .home
                .ask(0, rename(device(at), &format!("{at} at {turn}")));
        }
        desks.go_on();
        let count = desks.fars[0].waiting.len();
        desks.take(0, count);
    }
    assert_eq!(desks.fars[0].completes, 1);
    assert_eq!(desks.fars[0].devices.len(), 30);
}

/// Otherwise a chat that begins again and again would fill the line.
#[test]
fn what_is_on_its_way_counts_for_the_line_and_not_for_the_chat() {
    let mut desks = Desks::with_devices(20, 1, 1);
    desks.fars[0].reads = false;
    for _ in 0..5 {
        desks.fars[0].waiting.clear();
        desks.fars[0].stream += 1;
        let stream = desks.fars[0].stream;
        desks.say(0, &ToDesk::Open { stream });
        desks.go_on();
        let count = desks.fars[0].waiting.len();
        assert_eq!(count, if stream == 2 { 16 } else { 0 });
    }
    desks.say(0, &ToDesk::Heard { count: ON_WAY });
    desks.go_on();
    assert_eq!(desks.fars[0].waiting.len(), usize::from(ON_WAY));
}

/// If a new event becomes a state, this fails until the desk marks something for it.
#[test]
fn every_state_makes_something_old() {
    let watched = PublicKey([1; 32]);
    for event in events() {
        let mut desk = Desk::default();
        let devices = Devices::default();
        let ways = [(device(1), FIRST_ACCEPTED)];
        desk.go_on(&ways, &devices, Duration::ZERO);
        desk.receive(
            ToDesk::Open { stream: 1 },
            device(1),
            FIRST_ACCEPTED,
            &devices,
        );
        desk.go_on(&ways, &devices, Duration::ZERO);
        let open = desk.visits[0].open.as_mut().unwrap();
        let shown = match &event {
            DevicesEvent::Details { device, .. }
            | DevicesEvent::Part { device, .. }
            | DevicesEvent::Picture { device, .. } => *device,
            _ => watched,
        };
        open.watch(Some(shown));
        desk.go_on(&ways, &devices, Duration::ZERO);
        assert_eq!(desk.deadline(), None);
        desk.heard(&event);
        let is_state = matches!(carry(&event), Carry::State | Carry::Page);
        assert_eq!(desk.deadline().is_some(), is_state, "{event:?}");
    }
}

fn is_page(event: &DevicesEvent) -> bool {
    carry(event) == Carry::Page
}

#[test]
fn the_page_here_stays_open_whoever_looks_as_well() {
    let mut desks = Desks::with_things(1, 2);
    let lamp = desks.thing(0);
    // The device is asked every two seconds.
    let is_fed = |desks: &mut Desks, others: usize| {
        for _ in 0..4 {
            desks.home.pcs[0].events.clear();
            let old = [0, 1].map(|at| desks.fars[at].count(is_page));
            desks.pass(3);
            assert!(desks.home.pcs[0].events.iter().any(is_page));
            for at in 0..2 {
                assert_eq!(desks.fars[at].count(is_page) > old[at], at < others);
            }
        }
        // Everybody has the newest one.
        let page = desks.devices().all[0].page();
        let first = |events: &[DevicesEvent]| {
            let mut events = events.iter().rev();
            events.find(|event| matches!(event, DevicesEvent::Details { .. })) == page.first()
        };
        assert!(first(&desks.home.pcs[0].events));
        for far in &desks.fars[..others] {
            assert!(first(&far.events));
        }
    };
    desks.home.ask(0, DevicesRequest::Watch(Some(lamp)));
    desks.pass(3);
    is_fed(&mut desks, 0);
    for at in [0, 1] {
        let watch = DevicesRequest::Watch(Some(lamp));
        assert_eq!(desks.ask(at, watch), Taken::Yes);
        is_fed(&mut desks, at + 1);
    }
    for at in [1, 0] {
        assert_eq!(desks.ask(at, DevicesRequest::Watch(None)), Taken::Yes);
        desks.settle();
        is_fed(&mut desks, at);
    }
}

#[test]
fn a_page_that_only_another_manager_has_open_is_not_for_the_chat_here() {
    let mut desks = Desks::with_things(1, 2);
    let lamp = desks.thing(0);
    let watch = DevicesRequest::Watch(Some(lamp));
    for at in [0, 1] {
        assert_eq!(desks.ask(at, watch.clone()), Taken::Yes);
    }
    desks.pass(6);
    assert_eq!(
        desks.home.pcs[0]
            .events
            .iter()
            .filter(|one| is_page(one))
            .count(),
        0
    );

    // One of them closes it, and the other one goes on.
    desks.ask(0, DevicesRequest::Watch(None));
    desks.settle();
    let old = [0, 1].map(|at| desks.fars[at].count(is_page));
    desks.pass(9);
    let new = [0, 1].map(|at| desks.fars[at].count(is_page));
    assert_eq!(old[0], new[0]);
    assert!(new[1] > old[1] + 2);

    // A line that ends closes it as well.
    desks.fars.pop();
    desks.set_ways();
    desks.settle();
    assert!(
        !desks
            .devices()
            .is_watched_by(Watcher::Manager(device(1001)), lamp)
    );
}

#[test]
fn an_answer_is_only_for_whoever_asked() {
    let mut desks = Desks::with_things(3, 2);
    // Everybody takes the same number.
    desks.home.ask(0, read(7, desks.thing(2)));
    let on = switch(7, desks.thing(0), true);
    assert_eq!(desks.ask(0, on), Taken::Yes);
    let unknown = DevicesRequest::Read {
        id: 7,
        device: desks.thing(1),
        function: "heater".into(),
    };
    assert_eq!(desks.ask(1, unknown), Taken::Yes);
    desks.pass(1);
    let answers = |events: &[DevicesEvent]| {
        let mut events = events.to_vec();
        events.retain(|event| carry(event) == Carry::Answer);
        events
    };
    let mine = answers(&desks.home.pcs[0].events);
    assert!(matches!(
        mine[..],
        [DevicesEvent::State {
            id: 7,
            on: false,
            ..
        }]
    ));
    let first = answers(&desks.fars[0].events);
    assert!(matches!(
        first[..],
        [DevicesEvent::State {
            id: 7,
            on: true,
            ..
        }]
    ));
    let failed = DevicesEvent::Failed {
        id: 7,
        problem: DeviceProblem::UnknownFunction,
    };
    assert_eq!(answers(&desks.fars[1].events), [failed]);

    // The chat here cannot take a number of others, so nobody gets its answer.
    desks.home.move_thing(0, None);
    desks.pass(1);
    assert_eq!(desks.ask(0, read(8, desks.thing(0))), Taken::Yes);
    for number in 0..10 {
        let request = DevicesRequest::Read {
            id: FROM_ANOTHER_PC + number,
            device: desks.thing(1),
            function: "heater".into(),
        };
        desks.home.ask(0, request);
    }
    desks.settle();
    assert_eq!(answers(&desks.fars[0].events).len(), 1);
    desks.home.pcs[0].events.clear();
    for id in [
        FROM_ANOTHER_PC,
        FROM_ANOTHER_PC + 1,
        2 * FROM_ANOTHER_PC - 1,
    ] {
        desks.home.ask(0, read(id, desks.thing(1)));
    }
    desks.home.ask(0, read(2 * FROM_ANOTHER_PC, desks.thing(1)));
    desks.pass(1);
    assert_eq!(answers(&desks.home.pcs[0].events).len(), 1);
}

#[test]
fn a_late_answer_goes_nowhere() {
    let mut desks = Desks::with_things(1, 2);
    let lamp = desks.thing(0);
    desks.home.move_thing(0, None);
    for how in 0..3 {
        assert_eq!(desks.ask(0, read(1, lamp)), Taken::Yes);
        match how {
            0 => desks.open(0),
            1 => {
                desks.say_bytes(0, &[200, 1]);
                desks.settle();
                let count = desks.fars[0].events.len();
                desks.home.ask(0, tag(lamp, "attic"));
                desks.settle();
                assert_eq!(desks.fars[0].events.len(), count, "nobody listens");
                desks.open(0);
            }
            _ => {
                let mut new = Far::new(0);
                new.line += 100;
                desks.fars[0] = new;
                desks.set_ways();
                desks.settle();
                assert_eq!(desks.fars[0].heres, 1);
                desks.open(0);
            }
        }
        desks.pass(20);
        desks.assert_same(0);
        for far in &desks.fars {
            assert_eq!(far.count(|one| carry(one) == Carry::Answer), 0, "{how}");
        }
        let events = &desks.home.pcs[0].events;
        assert!(
            events.iter().all(|one| carry(one) != Carry::Answer),
            "{how}"
        );
    }
    assert_eq!(desks.kept(0), 0);
}

/// The first number of a new line is 1 again.
#[test]
fn whoever_comes_with_an_old_line_or_stream_is_not_heard() {
    let mut desks = Desks::with_things(1, 1);
    let lamp = desks.thing(0);
    let request = tag(lamp, "attic");
    let ask = |stream| ToDesk::Ask {
        stream,
        number: 1,
        seen: 99,
        request: request.clone(),
    };
    desks.say(0, &ask(0));
    desks.say(0, &ask(2));
    desks.fars[0].line += 1;
    desks.say(0, &ask(1));
    assert!(desks.fars[0].took.is_empty());
    assert!(desks.devices().all[0].tags().is_empty());
}

#[test]
fn what_is_not_for_other_managers_does_nothing() {
    let mut home = Home::with_pcs_and_things(2, 1, true);
    home.join(1, "Kitchen");
    let mut desks = Desks::new(home, 1);
    desks.pass(3);
    let lamp = desks.thing(0);
    let access = Access {
        name: "Garage".try_into().unwrap(),
        password: Password("a long password".try_into().unwrap()),
    };
    let join = DevicesRequest::Setup {
        id: 1,
        device: lamp,
        setup: DeviceSetup::Join(access),
    };
    let mut all: Vec<DevicesRequest> = requests();
    all.retain(|request| way(request) != Way::Desk);
    all.push(join);
    all.extend(move_devices(2, &WifiName("Garage".into()), &[lamp]));
    let kitchen = desks.home.own_key(1);
    all.push(DevicesRequest::ChangeActive(kitchen));
    all.push(DevicesRequest::RunAutomation(kitchen));
    let before = desks.devices().save();
    desks.home.pcs[0].events.clear();
    for request in all {
        let what = format!("{request:?}");
        assert_eq!(desks.ask(0, request), no(DeviceProblem::Passive), "{what}");
        let events = &desks.home.pcs[0].events;
        assert!(events.is_empty(), "{what}: {events:?}");
        assert_eq!(desks.devices().save(), before, "{what}");
    }
    let pc = &desks.home.pcs[0];
    assert!(pc.keys.is_empty() && pc.restarts == 0);

    // Nobody can remove the one that keeps the list, and nobody goes by accident.
    let keys = [desks.home.own_key(0), desks.fars[0].key];
    for key in keys {
        let request = DevicesRequest::RemoveManager(key);
        assert_eq!(desks.ask(0, request), no(DeviceProblem::Passive));
    }
    assert_eq!(desks.devices().save(), before);
    assert_eq!(
        desks.ask(0, DevicesRequest::RemoveManager(kitchen)),
        Taken::Yes
    );
    assert_ne!(desks.devices().save(), before);
}

/// A person takes a right away, and another one gives a different one before they saw that.
#[test]
fn nobody_takes_back_what_they_did_not_see() {
    let mut desks = Desks::with_devices(2, 1, 2);
    let lamp = device(0);
    let allow = |rights| DevicesRequest::Allow {
        device: lamp,
        rights,
    };
    let rights = |desks: &Desks| desks.devices().all[0].rights;
    let develops = Rights {
        develop: true,
        ..NONE
    };
    assert_eq!(desks.ask(0, allow(NONE)), Taken::Yes);
    assert_eq!(
        desks.ask(1, allow(develops)),
        no(DeviceProblem::ChangedMeanwhile)
    );
    assert_eq!(rights(&desks), NONE);
    // The own change stops nobody.
    let observes = Rights {
        observe: true,
        ..NONE
    };
    assert_eq!(desks.ask(0, allow(observes)), Taken::Yes);

    // It is on its way, and the chat there did not take it yet.
    desks.fars[1].reads = false;
    desks.go_on();
    assert!(!desks.fars[1].waiting.is_empty());
    for request in [
        allow(develops),
        tag(lamp, "attic"),
        say(lamp, Harm::Harmless),
        DevicesRequest::Describe {
            id: 1,
            device: lamp,
            functions: vec![],
        },
        DevicesRequest::Introduce {
            id: 2,
            introduction: Introduction {
                asks: device(1),
                name: "light".into(),
                acts: lamp,
                function: "light".into(),
            },
        },
    ] {
        let what = format!("{request:?}");
        let expected = no(DeviceProblem::ChangedMeanwhile);
        assert_eq!(desks.ask(1, request), expected, "{what}");
    }
    // Another device is another thing.
    assert_eq!(desks.ask(1, tag(device(1), "attic")), Taken::Yes);
    // The last event of the block counts.
    let count = desks.fars[1].waiting.len();
    desks.take(1, count);
    let seen = desks.fars[1].taken;
    let changed = DevicesEvent::DeviceWifi(desks.devices().all[0].wifi_now());
    let events = &desks.fars[1].events;
    let end = events.iter().rposition(|event| *event == changed).unwrap();
    let end = seen - (events.len() - 1 - end) as u32;
    let too_early = desks.ask_after(1, end - 1, allow(develops));
    assert_eq!(too_early, no(DeviceProblem::ChangedMeanwhile));
    assert_eq!(desks.ask_after(1, end, allow(develops)), Taken::Yes);
    assert_eq!(rights(&desks), develops);

    // The person here changes something as well.
    desks.fars[1].reads = true;
    desks.settle();
    let folders = |name: &str| DevicesRequest::Folders(vec![name.into()]);
    desks.home.ask(0, folders("Room"));
    assert_eq!(
        desks.ask(1, folders("Floor")),
        no(DeviceProblem::ChangedMeanwhile)
    );
    desks.settle();
    assert_eq!(desks.ask(1, folders("Floor")), Taken::Yes);
}

/// A new chat begins with the own copy, so it did not see an edit that is on its way.
#[test]
fn a_new_chat_has_not_seen_what_the_last_one_saw() {
    let mut desks = Desks::with_devices(1, 1, 2);
    assert_eq!(desks.ask(0, tag(device(0), "attic")), Taken::Yes);
    desks.settle();
    desks.open(1);
    let request = tag(device(0), "garage");
    assert_eq!(
        desks.ask(1, request.clone()),
        no(DeviceProblem::ChangedMeanwhile)
    );
    desks.settle();
    assert_eq!(desks.ask(1, request), Taken::Yes);
}

#[test]
fn of_many_tags_only_the_one_that_is_old_is_refused() {
    let mut desks = Desks::with_devices(MAX_DEVICES, 1, 2);
    let seen = desks.fars[1].taken;
    let last = device(MAX_DEVICES - 1);
    assert_eq!(desks.ask(0, tag(last, "attic")), Taken::Yes);
    for at in 0..MAX_DEVICES {
        // The others go on meanwhile, and the person clicked before that.
        if at % 50 == 0 {
            desks.settle();
        }
        let result = desks.ask_after(1, seen, tag(device(at), "garage"));
        let expected = match device(at) == last {
            true => no(DeviceProblem::ChangedMeanwhile),
            false => Taken::Yes,
        };
        assert_eq!(result, expected, "{at}");
    }
    let tags = desks.devices().all.iter().map(|device| &device.tags()[0]);
    let garages = tags.filter(|tag| tag.value == "garage").count();
    assert_eq!(garages, MAX_DEVICES - 1);
}

#[test]
fn a_yes_to_a_lamp_is_none_to_a_heater() {
    let mut desks = Desks::with_things(1, 2);
    let lamp = desks.thing(0);
    let is_on = |desks: &Desks| desks.home.things[0].0.board.pin(8) == Some(true);
    // Somebody sorted it, and it is still harmless.
    let seen = desks.fars[1].taken;
    assert_eq!(desks.ask(0, tag(lamp, "attic")), Taken::Yes);
    assert_eq!(desks.ask_after(1, seen, switch(1, lamp, true)), Taken::Yes);
    desks.pass(1);
    assert!(is_on(&desks));

    let seen = desks.fars[1].taken;
    assert_eq!(desks.ask(0, say(lamp, Harm::Possible)), Taken::Yes);
    let result = desks.ask_after(1, seen, switch(2, lamp, false));
    assert_eq!(result, no(DeviceProblem::ChangedMeanwhile));
    desks.pass(1);
    assert!(is_on(&desks));
    let seen = desks.fars[1].taken;
    assert_eq!(desks.ask_after(1, seen, switch(3, lamp, false)), Taken::Yes);
    desks.pass(1);
    assert!(!is_on(&desks));
}

/// The list changes only when the device has taken it.
#[test]
fn a_description_on_its_way_counts_as_an_edit() {
    let mut desks = Desks::with_things(1, 2);
    let lamp = desks.thing(0);
    let describe = |id, name: &str| DevicesRequest::Describe {
        id,
        device: lamp,
        functions: vec![output(name, 8)],
    };
    let place = desks.home.things[0].1;
    desks.home.move_thing(0, None);
    desks.pass(1);
    assert_eq!(desks.ask(0, describe(1, "lamp")), Taken::Yes);
    desks.settle();
    // This block was made before the device answered.
    let refused = no(DeviceProblem::ChangedMeanwhile);
    assert_eq!(desks.ask(1, describe(1, "heater")), refused);
    // The device never answers.
    desks.pass(30);
    let is_failed = |event: &DevicesEvent| matches!(event, DevicesEvent::Failed { id: 1, .. });
    assert_eq!(desks.fars[0].count(is_failed), 1);
    assert_eq!(desks.fars[1].count(is_failed), 0);

    desks.home.move_thing(0, Some(place));
    desks.pass(90);
    let seen = desks.fars[1].taken;
    assert_eq!(desks.ask(0, describe(2, "lamp")), Taken::Yes);
    desks.pass(3);
    let is_done = |event: &DevicesEvent| matches!(event, DevicesEvent::Described { id: 2, .. });
    assert_eq!(desks.fars[0].count(is_done), 1);
    assert_eq!(desks.ask_after(1, seen, describe(2, "heater")), refused);
    // The same for the person here.
    desks.home.ask(0, describe(3, "light"));
    assert_eq!(desks.ask(1, describe(3, "heater")), refused);
    desks.pass(3);
    assert_eq!(desks.ask(1, describe(4, "heater")), Taken::Yes);
}

#[test]
fn a_page_that_changes_all_the_time_refuses_no_click() {
    let mut desks = Desks::with_things(1, 2);
    let lamp = desks.thing(0);
    let clicked = desks.fars[1].taken;
    for at in [0, 1] {
        assert_eq!(desks.ask(at, DevicesRequest::Watch(Some(lamp))), Taken::Yes);
    }
    for turn in 0..10 {
        desks.pass(3);
        let request = tag(lamp, &format!("tag {turn}"));
        assert_eq!(desks.ask_after(1, clicked, request), Taken::Yes);
        assert_eq!(
            desks.ask_after(1, clicked, say(lamp, Harm::Harmless)),
            Taken::Yes
        );
    }
}

#[test]
fn an_answer_comes_behind_the_new_state_of_its_device() {
    let mut desks = Desks::with_things(2, 1);
    let lamp = desks.thing(1);
    // The other device is old as well and would be first.
    desks.home.ask(0, tag(desks.thing(0), "attic"));
    assert_eq!(desks.ask(0, switch(4, lamp, true)), Taken::Yes);
    let before = desks.fars[0].events.len();
    desks.settle();
    let events = &desks.fars[0].events[before..];
    let answer = events.iter().position(|event| {
        matches!(
            event,
            DevicesEvent::State {
                id: 4,
                on: true,
                ..
            }
        )
    });
    let answer = answer.expect("an answer");
    let is_on = |event: &DevicesEvent| matches!(event, DevicesEvent::Function { device, function, .. } if *device == lamp && function.on == Some(true));
    assert!(events[..answer].iter().any(is_on), "{events:?}");
}

/// What one of them waits for has an end, and the numbers of others count for nobody else.
#[test]
fn one_manager_cannot_wait_for_everything() {
    let mut desks = Desks::with_things(1, 2);
    let lamp = desks.thing(0);
    desks.home.move_thing(0, None);
    desks.pass(1);
    for id in 0..MOST_OPEN as u32 {
        assert_eq!(desks.ask(0, read(id, lamp)), Taken::Yes);
    }
    assert_eq!(desks.ask(0, read(99, lamp)), no(DeviceProblem::Busy));
    assert_eq!(desks.ask(0, tag(lamp, "attic")), Taken::Yes);
    assert_eq!(desks.ask(1, read(99, lamp)), Taken::Yes);
    desks.pass(30);
    let answers = |far: &Far| far.count(|event| carry(event) == Carry::Answer);
    assert_eq!(answers(&desks.fars[0]), MOST_OPEN);
    assert_eq!(answers(&desks.fars[1]), 1);
    assert_eq!(desks.ask(0, read(99, lamp)), Taken::Yes);
}

#[test]
fn what_makes_no_sense_is_refused_by_name() {
    let mut desks = Desks::with_devices(2, 1, 1);
    let request = rename(device(0), "lamp 1");
    assert_eq!(desks.ask(0, request.clone()), no(DeviceProblem::Name));
    assert_eq!(
        desks.ask(0, read(1, device(9))),
        no(DeviceProblem::UnknownDevice)
    );
    // The chat here hears the same.
    desks.home.ask(0, request);
    let refused = DevicesEvent::NotTaken {
        device: Some(device(0)),
        problem: DeviceProblem::Name,
    };
    assert_eq!(desks.home.pcs[0].events, [refused]);
    // Whoever looks at a device that is gone hears nothing.
    let watch = DevicesRequest::Watch(Some(device(9)));
    assert_eq!(desks.ask(0, watch), Taken::Yes);
    // Everything else arrives, also what changes nothing.
    let same = DevicesRequest::Allow {
        device: device(0),
        rights: desks.devices().all[0].rights,
    };
    // Nothing here has this name.
    for request in [same, say(device(0), Harm::Harmless)] {
        let before = desks.fars[0].events.len();
        assert_eq!(desks.ask(0, request), Taken::Yes);
        desks.settle();
        assert_eq!(desks.fars[0].events.len(), before + 3);
    }
}

#[test]
fn whoever_removed_a_device_hears_that_it_keeps_its_wifi() {
    let devices = {
        let mut devices = Devices::default();
        for at in 0..3 {
            devices.add(device(at), &format!("Lamp {at}"), &[]).unwrap();
        }
        devices
    };
    let ways = [
        (device(101), FIRST_ACCEPTED),
        (device(102), FIRST_ACCEPTED + 1),
    ];
    let mut desk = Desk::default();
    desk.go_on(&ways, &devices, Duration::ZERO);
    for (who, line) in ways {
        desk.receive(ToDesk::Open { stream: 1 }, who, line, &devices);
    }
    let remove = |at| DevicesRequest::Remove { device: device(at) };
    for (at, (who, line)) in ways.into_iter().enumerate() {
        let ask = ToDesk::Ask {
            stream: 1,
            number: 1,
            seen: 0,
            request: remove(at),
        };
        let steps = desk.receive(ask, who, line, &devices);
        assert_eq!(steps.last(), Some(&Step::Ask(remove(at))));
    }
    desk.asked(None, &remove(2), &devices);
    // The second one has gone.
    desk.go_on(&ways[..1], &devices, Duration::ZERO);
    let keeps = |at| DevicesEvent::KeepsWifi(format!("Lamp {at}"));
    let here = [0, 1, 2].map(|at| desk.take_answer(keeps(at)));
    assert_eq!(here, [None, Some(keeps(1)), Some(keeps(2))]);
    let steps = desk.go_on(&ways[..1], &devices, Duration::ZERO);
    let is_told = |step: &&Step| matches!(step, Step::Say(who, FromDesk::Event { event, .. }) if *who == ways[0].0 && **event == keeps(0));
    // The window is full before that.
    desk.receive(ToDesk::Heard { count: 16 }, ways[0].0, ways[0].1, &devices);
    let more = desk.go_on(&ways[..1], &devices, Duration::ZERO);
    assert_eq!(steps.iter().chain(&more).filter(is_told).count(), 1);
}

fn paired(id: u32, device: PublicKey, name: &str, is_typed: bool) -> ToDesk {
    ToDesk::Paired {
        stream: 1,
        id,
        device,
        name: name.into(),
        is_typed,
        at: vec!["192.168.1.77:48630".parse().unwrap()],
        functions: vec![],
    }
}

#[test]
fn a_device_that_another_manager_paired_is_added_once() {
    let mut desks = Desks::with_devices(2, 1, 2);
    let new = FakeDevice::new(&[]).key();
    desks.say(0, &paired(5, new, "Thermometer", false));
    desks.settle();
    let done = |id, device| DevicesEvent::Paired { id, device };
    assert!(desks.fars[0].has(&done(5, new)));
    assert_eq!(desks.fars[0].events.last(), Some(&done(5, new)));
    assert_eq!(desks.devices().name(new), Some("Thermometer"));
    for at in [0, 1] {
        desks.assert_same(at);
    }
    assert!(!desks.fars[1].has(&done(5, new)));
    assert!(!desks.home.pcs[0].events.contains(&done(5, new)));

    // The answer got lost, and somebody gave it another name meanwhile.
    assert_eq!(desks.ask(1, rename(new, "Attic")), Taken::Yes);
    desks.say(0, &paired(6, new, "Thermometer", false));
    desks.settle();
    assert!(desks.fars[0].has(&done(6, new)));
    assert_eq!(desks.devices().name(new), Some("Attic"));
    assert_eq!(desks.devices().count(), 3);
    desks.say(0, &paired(7, new, "Cellar", true));
    assert_eq!(desks.devices().name(new), Some("Cellar"));

    // A name never stops it, because the device belongs to the unit already.
    for (wish, expected) in [
        ("Lamp 1", "Lamp 2"),
        ("lamp 1", "lamp 3"),
        ("Cellar", "Cellar 2"),
        ("no/name", "Device"),
        ("", "Device 2"),
        ("Lamp 65535", "Lamp 65535"),
        ("LAMP 65535", "LAMP 65536"),
        ("The light in the attic 9", "The light in the attic 9"),
        ("the light in the attic 9", "the light in the atti 10"),
        ("Der Küchentischleuchter", "Der Küchentischleuchter"),
        ("Der KüchentischleuchteR", "Der Küchentischleucht 2"),
    ] {
        let key = FakeDevice::new(&[]).key();
        desks.say(0, &paired(8, key, wish, true));
        assert_eq!(desks.devices().name(key), Some(expected));
    }
    desks.settle();
    desks.assert_same(0);
}

#[test]
fn not_every_device_is_added() {
    let mut home = Home::with_unit(2, MAX_DEVICES - 1);
    home.join(1, "Kitchen");
    let kitchen = home.own_key(1);
    let mut desks = Desks::new(home, 1);
    let not = |id, problem| DevicesEvent::NotPaired { id, problem };
    for (id, key) in [
        (1, PublicKey([0; 32])),
        (2, kitchen),
        (3, desks.home.own_key(0)),
    ] {
        desks.say(0, &paired(id, key, "Lamp", false));
        desks.settle();
        assert!(desks.fars[0].has(&not(id, PairingProblem::Nonsense)));
    }
    let keys = [0; 2].map(|_| FakeDevice::new(&[]).key());
    for (at, key) in keys.into_iter().enumerate() {
        desks.say(0, &paired(4 + at as u32, key, "New", false));
    }
    desks.settle();
    assert!(desks.fars[0].has(&DevicesEvent::Paired {
        id: 4,
        device: keys[0]
    }));
    assert!(desks.fars[0].has(&not(5, PairingProblem::Full)));

    // While the list changes hands, there is no word, and it is said again.
    desks.home.pcs[0].center.devices.seat_mut().pause(true);
    let count = desks.fars[0].events.len();
    desks.say(0, &paired(6, keys[0], "New", false));
    assert_eq!(
        desks.ask(0, tag(keys[0], "attic")),
        no(DeviceProblem::NotReached)
    );
    desks.settle();
    assert_eq!(desks.fars[0].events.len(), count);
}

/// The list is longer than what the line has room for, so the others get it in pieces.
#[test]
fn the_next_one_says_so_when_the_others_have_its_list() {
    let mut home = Home::with_unit(3, MAX_DEVICES);
    for at in 0..MAX_DEVICES {
        let functions = [output("light", 8), output("heater", 9)];
        home.pcs[0]
            .center
            .devices
            .know(device(at), &functions, "in the attic");
    }
    assert!(home.pcs[0].center.devices.save().len() > 45 * 1024);
    home.join(1, "Kitchen");
    home.join(2, "Office");
    home.pass(5);
    let office = home.own_key(2);
    home.ask(0, DevicesRequest::ChangeActive(office));
    let mut lines = BTreeMap::new();
    for _ in 0..60 {
        home.pass(1);
        for visit in &home.pcs[2].center.desk.visits {
            let old = lines.insert(visit.who.0, visit.line);
            assert!(old.is_none_or(|old| old == visit.line), "it began again");
        }
        for at in [0, 1] {
            let is_told = lines.contains_key(&home.own_key(at).0);
            let unit = home.pcs[at].center.devices.unit().unwrap();
            assert!(!is_told || unit.role.active == office);
            assert_ne!(home.pcs[at].center.desk_state(), DeskState::Older);
        }
    }
    assert_eq!(lines.len(), 2);
    assert!(home.pcs[0].center.desk.visits.is_empty());
}

/// The other manager checks this as well, but its word is not enough.
#[test]
fn what_a_manager_says_about_a_device_is_checked() {
    let devices = Devices::default();
    let ways = [(device(101), FIRST_ACCEPTED)];
    let mut desk = Desk::default();
    desk.go_on(&ways, &devices, Duration::ZERO);
    let mut hear = |message| desk.receive(message, ways[0].0, ways[0].1, &devices);
    let new = FakeDevice::new(&[]).key();
    let sensors = Function {
        name: "sensors".try_into().unwrap(),
        pin: 4,
        kind: Kind::Bus { clock: 5 },
    };
    let place: SocketAddr = "192.168.1.77:48630".parse().unwrap();
    let paired = |functions: Vec<Function>| ToDesk::Paired {
        stream: 1,
        id: 1,
        device: new,
        name: "Thermometer".into(),
        is_typed: false,
        at: vec![place; 5],
        functions,
    };
    let at_cable = ToDesk::AtCable {
        stream: 1,
        device: new,
    };
    // Nobody has opened it yet.
    assert_eq!(hear(paired(vec![])), []);
    assert_eq!(hear(at_cable.clone()), []);
    hear(ToDesk::Open { stream: 1 });
    assert_eq!(hear(at_cable), [Step::AtCable(new)]);
    let many = vec![sensors.clone(); MAX_FUNCTIONS + 1];
    for (functions, expected) in [
        (vec![sensors.clone()], vec![sensors.clone()]),
        (vec![sensors, output("heater", 9)], vec![]),
        (many, vec![]),
    ] {
        let steps = hear(paired(functions));
        let [Step::Add(_, new)] = &steps[..] else {
            panic!("{steps:?}");
        };
        assert_eq!((&new.functions, new.at.len()), (&expected, MOST_PLACES));
    }
}
