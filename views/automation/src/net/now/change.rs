//! Changes what the view shows, from the words of a person, and keeps it. It changes nothing
//! else, so it happens at once and nobody has to agree.

use alloc::{string::String, vec::Vec};
use evolos_actions::{Keeps, RoomsWish, room_kind};
use evolos_elements::names::same_letters;
use evolos_protocol::{AutomationRequest, MAX_ROOM_VIEWS, MOST_LARGER, RoomPart, RoomView};

use super::{sight::is_everything, words};
use crate::{
    net::{
        model::Key,
        propose::{Candidate, fits},
        state::{Page, Step},
    },
    nets::About,
    state::{Action, Automation},
};

/// Why a view cannot show what a person wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoSight {
    /// Nothing in the open net has this name.
    Unknown(String),
    /// A view cannot show a whole room and something from everywhere.
    Mixed,
    /// Nothing would be left.
    Nothing,
    /// The sentence names more than a view can have.
    Many,
    /// Nobody has kept this view.
    NotKept,
    /// There are as many views as EvolOS can keep.
    Full,
    /// Automation cannot save anything now.
    NotNow,
}

impl Automation {
    /// Whether the page with the rooms is open.
    pub fn shows_rooms(&self) -> bool {
        self.net.page == Page::Now && !self.is_empty()
    }

    /// Shows what the person wants to see. Either all of it happens, or nothing.
    pub fn see(&mut self, wish: &RoomsWish) -> Result<(), NoSight> {
        self.refresh_net();
        if wish.keeps.is_some() && !self.may_change_nets() {
            return Err(NoSight::NotNow);
        }
        let sight = &self.net.sight;
        let (mut view, mut of) = (sight.view.clone(), sight.of);
        let net = view.net;
        let fresh = || RoomView {
            net,
            ..RoomView::default()
        };
        if wish.starts_over {
            (view, of) = (fresh(), None);
        }
        let kept = match &wish.shows[..] {
            [name] => self.view_named(name),
            _ => None,
        };
        let forgets = wish.keeps == Some(Keeps::NoLonger);
        if forgets && kept.is_none() {
            match wish.shows.first() {
                Some(name) => return Err(NoSight::Unknown(name.clone())),
                None if of.is_none() => return Err(NoSight::NotKept),
                None => {}
            }
        }
        let mut only = self.parts_named(&wish.only)?;
        if let Some((number, kept)) = kept {
            (view, of) = (kept.clone(), Some(number));
        } else {
            only.extend(self.parts_named(&wish.shows)?);
        }
        if !only.is_empty() {
            // That is another view, and the kept one stays as it is.
            let larger = view.larger;
            (view, of) = (
                RoomView {
                    only,
                    larger,
                    ..fresh()
                },
                None,
            );
        }
        for part in self.parts_named(&wish.also)? {
            view.without.retain(|one| *one != part);
            if view.only.is_empty() || view.only.contains(&part) {
                continue;
            }
            let is_same_sort = |one: &RoomPart| one.is_room() == part.is_room();
            if !view.only.iter().any(is_same_sort) {
                return Err(NoSight::Mixed);
            }
            view.only.push(part);
        }
        for part in self.parts_named(&wish.without)? {
            let had = view.only.len();
            view.only.retain(|one| *one != part);
            if view.only.is_empty() && had > 0 {
                return Err(NoSight::Nothing);
            }
            if view.only.len() == had && !view.without.contains(&part) {
                view.without.push(part);
            }
        }
        let larger = view.larger.saturating_add(wish.larger);
        view.larger = larger.clamp(-MOST_LARGER, MOST_LARGER);
        if !view.is_good() {
            return Err(NoSight::Many);
        }
        if let Some(keeps) = &wish.keeps {
            self.can_keep(keeps, of)?;
        }
        let is_kept = || of.and_then(|number| self.nets.view(number)) == Some(&view);
        let keeps_first = wish.where_shown && wish.keeps.is_none() && !is_kept();
        if keeps_first {
            if !self.may_keep_view() {
                return Err(NoSight::NotNow);
            }
            self.can_keep(&Keeps::Now(None), of)?;
        }
        self.nets.choose(view.net);
        self.look_at(view, of);
        match &wish.keeps {
            Some(Keeps::Now(name)) => self.keep(name.as_deref()),
            Some(Keeps::Name(name)) => self.rename(name),
            Some(Keeps::NoLonger) => self.drop_view(),
            None if keeps_first => {
                // "Everything" is the name of the way back.
                let has_no_name = is_everything(&self.net.sight.view) && of.is_none();
                let other = self.view_named(words::OVERVIEW);
                let is_free = other.is_none_or(|(_, view)| is_everything(view));
                self.keep((has_no_name && is_free).then_some(words::OVERVIEW));
            }
            None => {}
        }
        if wish.where_shown {
            self.act(Action::Net(Step::Screens));
        }
        Ok(())
    }

    fn can_keep(&self, keeps: &Keeps, of: Option<u32>) -> Result<(), NoSight> {
        let number = match keeps {
            Keeps::Now(Some(name)) => self.view_named(name).map(|(number, _)| number),
            Keeps::Now(None) | Keeps::Name(_) => of,
            Keeps::NoLonger => return Ok(()),
        };
        let name = match keeps {
            Keeps::Now(name) => name.as_deref(),
            Keeps::Name(name) => Some(name.as_str()),
            Keeps::NoLonger => None,
        };
        let named = RoomView {
            name: name.unwrap_or_default().into(),
            ..RoomView::default()
        };
        if !named.is_good() {
            return Err(NoSight::Many);
        }
        let is_full = number.is_none() && self.nets.views().count() >= MAX_ROOM_VIEWS;
        if is_full { Err(NoSight::Full) } else { Ok(()) }
    }

    /// One of the open net comes first.
    fn view_named(&self, name: &str) -> Option<(u32, &RoomView)> {
        let is_it = |view: &RoomView| same_letters(&self.name_of_view(view), name).is_eq();
        let named = || self.nets.views().filter(|(_, view)| is_it(view));
        let here = named().find(|(_, view)| view.net == self.net.sight.view.net);
        here.or_else(|| named().next())
    }

    fn look_at(&mut self, view: RoomView, of: Option<u32>) {
        let sight = &mut self.net.sight;
        (sight.view, sight.of) = (view, of);
        self.net.place = None;
        self.net.sight.sent = None;
        self.nets.forget_not_saved(About::View);
        self.filtered();
        self.hover = None;
    }

    /// What the person calls like this. Of several things with the same name, all are meant,
    /// because they are only shown.
    fn parts_named(&self, names: &[String]) -> Result<Vec<RoomPart>, NoSight> {
        let mut parts: Vec<RoomPart> = Vec::new();
        for name in names {
            let found = self.part_named(name);
            if found.is_empty() {
                return Err(NoSight::Unknown(name.clone()));
            }
            for part in found {
                if !parts.contains(&part) {
                    parts.push(part);
                }
            }
        }
        Ok(parts)
    }

    fn part_named(&self, name: &str) -> Vec<RoomPart> {
        let all = self.candidates();
        for way in 0..4 {
            // A room or a group can be called "Lights", and a single lamp as well. But
            // whoever says "the light" wants to see all of them.
            if way == 2
                && let Some(kind) = room_kind(name)
            {
                return Vec::from([kind]);
            }
            let named = all
                .iter()
                .filter(|one| one.names.iter().any(|own| fits(own, name, way)));
            let named: Vec<&RoomPart> = named.map(|one| &one.is).collect();
            let of_sort = |is_it: fn(&RoomPart) -> bool| {
                let some = named.iter().filter(|part| is_it(part));
                some.map(|part| (*part).clone()).collect::<Vec<_>>()
            };
            let rooms = of_sort(RoomPart::is_room);
            if !rooms.is_empty() {
                return rooms;
            }
            let groups = of_sort(|part| matches!(part, RoomPart::Group(_)));
            if !groups.is_empty() {
                return groups;
            }
            if !named.is_empty() && (way > 1 || room_kind(name).is_none()) {
                return of_sort(|_| true);
            }
        }
        Vec::new()
    }

    fn candidates(&self) -> Vec<Candidate<RoomPart>> {
        let model = &self.net.model;
        let rooms = model.places.iter();
        let rooms = rooms.filter(|place| matches!(place.key, Key::Room(_)));
        let rooms = rooms.map(|place| (place.name.clone(), RoomPart::Room(place.name.clone())));
        let groups = self.groups.all();
        let groups = groups.filter(|(_, known)| self.is_group_in_net(known));
        let groups =
            groups.map(|(number, known)| (known.group.name.clone(), RoomPart::Group(number)));
        let named = rooms.chain(groups).map(|(name, is)| Candidate {
            names: Vec::from([name]),
            room: None,
            is,
        });
        let things = self.all_named().into_iter().map(|one| Candidate {
            names: one.names,
            room: one.room,
            is: RoomPart::Thing(one.is),
        });
        named.chain(things).collect()
    }
}

/// Views that a person keeps.
impl Automation {
    /// The kept views of all nets, and what they are called.
    pub fn room_views(&self) -> Vec<(u32, String)> {
        let views = self.nets.views();
        let views = views.map(|(number, view)| (number, self.name_of_view(view)));
        views.collect()
    }

    /// Opens a kept view from outside, such as from the menu.
    pub fn open_room_view(&mut self, number: u32) {
        if self.nets.view(number).is_none() {
            return;
        }
        self.act(Action::Net(Step::Now));
        self.act(Action::Net(Step::Show(Some(number))));
        self.net.sight.came = Some(number);
    }

    /// Whether the person sees just what they have opened from outside.
    pub(in crate::net) fn is_as_it_came(&self) -> bool {
        let sight = &self.net.sight;
        sight.came.is_some()
            && sight.of == sight.came
            && self.kept_view() == Some(&sight.view)
            && !self.net.shows_place()
    }

    /// The view as it was kept, if it is one.
    pub(super) fn kept_view(&self) -> Option<&RoomView> {
        self.nets.view(self.net.sight.of?)
    }

    pub(in crate::net) fn show_view(&mut self, number: Option<u32>) -> Step {
        let kept = number.and_then(|number| self.nets.view(number).cloned());
        let net = self.net.sight.view.net;
        let of = number.filter(|_| kept.is_some());
        if let Some(kept) = &kept {
            self.nets.choose(kept.net);
        } else {
            self.net.sight.came = None;
        }
        let view = kept.unwrap_or(RoomView {
            net,
            ..RoomView::default()
        });
        self.look_at(view, of);
        Step::Show(of)
    }

    /// Without a name, the one that is open changes, or there is a new one. With a name, the
    /// view with that name does.
    pub(in crate::net) fn keep(&mut self, name: Option<&str>) {
        let sight = &self.net.sight;
        let mut view = sight.view.clone();
        let mut number = sight.of;
        if let Some(name) = name {
            let named = self.view_named(name);
            number = named.map(|(number, _)| number);
            view.name = name.into();
        }
        // Whoever looks at one room wants to keep that.
        let room = self
            .room_in_sight()
            .map(|place| &self.net.model.places[place]);
        if let Some(room) = room
            && matches!(room.key, Key::Room(_))
            && !view.only.iter().any(RoomPart::is_room)
        {
            view.only.push(RoomPart::Room(room.name.clone()));
        }
        self.save_view(number, view);
    }

    fn rename(&mut self, name: &str) {
        let sight = &self.net.sight;
        let view = RoomView {
            name: name.into(),
            ..sight.view.clone()
        };
        self.save_view(sight.of, view);
    }

    fn save_view(&mut self, number: Option<u32>, view: RoomView) {
        let is_full = number.is_none() && self.nets.views().count() >= MAX_ROOM_VIEWS;
        if !self.may_keep_view() || is_full || !view.is_good() {
            return;
        }
        let id = self.next_id();
        self.nets.begin(id, About::View, self.now);
        self.look_at(view.clone(), number);
        self.net.sight.sent = Some(view.clone());
        self.effects
            .push(AutomationRequest::SaveView { id, number, view });
    }

    /// It stays in sight, so the person can keep it again.
    pub(in crate::net) fn drop_view(&mut self) {
        let Some(number) = self.net.sight.of.filter(|_| self.may_keep_view()) else {
            return;
        };
        let id = self.next_id();
        self.nets.begin(id, About::View, self.now);
        self.effects
            .push(AutomationRequest::RemoveView { id, number });
    }

    pub(super) fn may_keep_view(&self) -> bool {
        self.may_change_nets() && !self.nets.is_saving(About::View)
    }

    /// The cell has told of a view.
    pub(crate) fn follow_view(&mut self, number: u32, view: RoomView) {
        let sight = &mut self.net.sight;
        let is_sent = sight.of.is_none() && sight.sent.as_ref() == Some(&view);
        if is_sent {
            sight.of = Some(number);
        }
        // Somebody else has changed what the person looks at.
        let old = self.nets.view(number);
        if sight.of == Some(number) && old == Some(&sight.view) {
            sight.view = view.clone();
        }
        self.nets.learn_view(number, view);
        self.net.changed();
    }

    pub(crate) fn follow_gone_view(&mut self, number: u32) {
        self.nets.remove_view(number);
        let sight = &mut self.net.sight;
        if sight.of == Some(number) {
            (sight.of, sight.view.name) = (None, String::new());
        }
        if sight.came == Some(number) {
            sight.came = None;
        }
        self.net.changed();
    }

    pub(crate) fn view_answered(&mut self) {
        self.net.sight.sent = None;
        // The button that the person has used is another one now.
        let did = [Step::Keep, Step::Drop].map(|step| Some(Action::Net(step)));
        if did.contains(&self.focus) {
            let next = self
                .net
                .sight
                .of
                .map_or(Step::Keep, |of| Step::Show(Some(of)));
            self.go(Some(Action::Net(next)));
        }
    }

    /// Whether Escape leads back to everything, or to the view that the person opened.
    pub(in crate::net) fn is_sight_changed(&self) -> bool {
        !is_everything(&self.net.sight.view)
    }

    /// What a step about the view means now, for somebody who sees an older picture.
    pub(in crate::net) fn about_view_step(&self, step: Step) -> u64 {
        let of = match step {
            Step::Show(number) => number,
            _ => self.net.sight.of,
        };
        let kept = of.and_then(|number| self.nets.view(number));
        let view = kept.unwrap_or(&self.net.sight.view);
        evolos_setup::key_of(&(of, self.name_of_view(view)))
    }
}
