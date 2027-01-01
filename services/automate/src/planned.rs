//! What is saved of nets, plans and views, as a part of the whole state. Another EvolOS may have
//! written it, so nothing in it is believed.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use evolos_device::MAX_NAME;
use evolos_protocol::{
    LONGEST, MAX_NETS, MAX_PLANS, MAX_ROOM_VIEWS, MAX_THINGS, Net, Plan, RoomView, ThingId,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::memory::{Unreadable, read_all};

/// The first net has this number, also if nobody ever said anything about it.
pub const FIRST: u32 = 1;
/// Bytes in the name of a time zone.
pub const MAX_ZONE: usize = 64;

/// By their numbers.
pub type SavedNets = BTreeMap<u32, Net>;
pub type SavedPlans = BTreeMap<u32, Plan>;
pub type SavedViews = BTreeMap<u32, RoomView>;
/// What plans have switched on and will switch off again.
pub type Stills = BTreeMap<ThingId, Still>;

/// Part of what is saved, so it keeps its form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Still {
    pub plan: u32,
    /// Seconds since 1970, or 0 if nobody knew the time or the end.
    pub ends: u64,
    /// It stays on for at most so many seconds after a restart, whatever the clock says.
    pub lasts: u32,
}

/// Its fields are saved in this order, so it keeps its form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Planned {
    /// Never empty.
    pub nets: SavedNets,
    /// The last number that a net got. It never gets another one.
    pub last_net: u32,
    pub plans: SavedPlans,
    pub last_plan: u32,
    /// The IANA name of the time zone, or empty.
    pub zone: String,
    pub still: Stills,
    /// Written after all the rest, and only if there ever was one: see [`Planned::write`].
    #[serde(skip)]
    pub views: SavedViews,
    /// The last number that a view got.
    #[serde(skip)]
    pub last_view: u32,
}

impl Default for Planned {
    fn default() -> Self {
        Planned {
            nets: SavedNets::from([(FIRST, Net::default())]),
            last_net: FIRST,
            plans: SavedPlans::new(),
            last_plan: 0,
            zone: String::new(),
            still: Stills::new(),
            views: SavedViews::new(),
            last_view: 0,
        }
    }
}

impl Planned {
    /// Without that, a state stays as it was before there were nets, so an older EvolOS
    /// beside this one can read it. The time zone alone is no reason, because each chat
    /// tells it, and only plans need it.
    pub fn is_worth_saving(&self) -> bool {
        let is_default = self.last_net == FIRST
            && self.last_plan == 0
            && self.plans.is_empty()
            && self.still.is_empty()
            && self.nets == Planned::default().nets;
        !is_default || self.has_views()
    }

    /// Also if none is left, because no number comes twice.
    pub fn has_views(&self) -> bool {
        !self.views.is_empty() || self.last_view > 0
    }

    /// The parts in their order. Views are only there if [`Planned::has_views`] says so.
    pub fn write(&self) -> Vec<u8> {
        let mut data = postcard::to_allocvec(self).expect("it can always be written");
        if self.has_views() {
            let views = postcard::to_allocvec(&(&self.views, self.last_view));
            data.extend(views.expect("it can always be written"));
        }
        data
    }

    /// `None` ends it, and all its plans and views.
    pub fn put_net(&mut self, number: u32, net: Option<Net>) {
        match net {
            Some(net) => _ = self.nets.insert(number, net),
            None => {
                self.nets.remove(&number);
                self.plans.retain(|_, plan| plan.net != number);
                self.views.retain(|_, view| view.net != number);
            }
        }
    }

    pub fn put_view(&mut self, number: u32, view: Option<RoomView>) {
        match view {
            Some(view) => _ = self.views.insert(number, view),
            None => _ = self.views.remove(&number),
        }
    }

    pub fn put_plan(&mut self, number: u32, plan: Option<Plan>) {
        match plan {
            Some(plan) => _ = self.plans.insert(number, plan),
            None => _ = self.plans.remove(&number),
        }
    }

    pub fn has_room(&self) -> bool {
        self.nets.len() <= MAX_NETS
            && self.plans.len() <= MAX_PLANS
            && self.views.len() <= MAX_ROOM_VIEWS
    }

    /// Bytes of what a person said, or would be asked to say again.
    pub fn said_bytes(&self) -> usize {
        // The zone can come later, and must not be too much then.
        let zone = MAX_ZONE.saturating_sub(self.zone.len());
        self.bytes() - bytes(&self.still) + zone
    }

    pub fn bytes(&self) -> usize {
        let views = self.has_views();
        bytes(self)
            + if views {
                bytes(&(&self.views, self.last_view))
            } else {
                0
            }
    }

    /// Takes what is newer in `own` than in this one, which device management has. `kept`
    /// is what it had before, as far as Automation knows. See [`crate::memory::Memory::take`].
    /// `fits` says whether a person can have said all of it.
    pub fn take(
        &mut self,
        own: Planned,
        kept: &Planned,
        is_late: bool,
        fits: impl Fn(&Planned) -> bool,
    ) {
        let state = self.clone();
        let is_free = |net: &Net| *net != Net::default();
        for (number, net) in own.nets {
            let theirs = state.nets.get(&number);
            let is_newer = match theirs {
                // Nobody has said anything about the first one here.
                Some(_) if is_late => is_free(&net),
                None if is_late => {
                    is_free(&net) || own.plans.values().any(|plan| plan.net == number)
                }
                theirs => theirs.is_some_and(|one| kept.nets.get(&number) == Some(one)),
            };
            if is_newer && theirs != Some(&net) {
                let before = self.nets.insert(number, net);
                if !self.has_room() || !fits(self) {
                    self.nets.remove(&number);
                    self.nets.extend(before.map(|net| (number, net)));
                }
            }
        }
        for (number, plan) in own.plans {
            let theirs = state.plans.get(&number);
            let is_newer =
                is_late || theirs.is_some_and(|one| kept.plans.get(&number) == Some(one));
            // Whoever removed its net wanted that it goes too.
            let has_net = self.nets.contains_key(&plan.net);
            if is_newer && has_net && theirs != Some(&plan) {
                let before = self.plans.insert(number, plan);
                if !self.has_room() || !fits(self) {
                    self.plans.remove(&number);
                    self.plans.extend(before.map(|plan| (number, plan)));
                }
            }
        }
        for (number, view) in own.views {
            let theirs = state.views.get(&number);
            let is_newer =
                is_late || theirs.is_some_and(|one| kept.views.get(&number) == Some(one));
            let has_net = self.nets.contains_key(&view.net);
            if is_newer && has_net && theirs != Some(&view) {
                let before = self.views.insert(number, view);
                if !self.has_room() || !fits(self) {
                    self.views.remove(&number);
                    self.views.extend(before.map(|view| (number, view)));
                }
            }
        }
        self.last_view = self.last_view.max(own.last_view);
        self.last_net = self.last_net.max(own.last_net);
        self.last_plan = self.last_plan.max(own.last_plan);
        // A person here just said it, unless it is still the one from there.
        if !own.zone.is_empty() && (own.zone != kept.zone || self.zone.is_empty()) {
            self.zone = own.zone;
        }
        // What went off here since then is not on any more.
        self.still
            .retain(|id, one| own.still.contains_key(id) || kept.still.get(id) != Some(one));
        self.still.extend(own.still);
    }
}

/// How long something is once it is written.
pub fn bytes(what: &impl Serialize) -> usize {
    let size = postcard::ser_flavors::Size::default();
    postcard::serialize_with_flavor(what, size).expect("it can always be written")
}

/// What [`Planned::write`] wrote, and what follows after it.
pub fn read(data: &[u8], has_views: bool) -> Result<(Planned, &[u8]), Unreadable> {
    let (nets, data) = read_all::<(u32, Net)>(data, MAX_NETS)?;
    let (last_net, data) = read_one(data)?;
    let (plans, data) = read_all::<(u32, Plan)>(data, MAX_PLANS)?;
    let (last_plan, data) = read_one(data)?;
    let (zone, data) = read_one::<String>(data)?;
    let (still, data) = read_all::<(ThingId, Still)>(data, MAX_THINGS)?;
    let (views, last_view, data) = if has_views {
        let (views, data) = read_all::<(u32, RoomView)>(data, MAX_ROOM_VIEWS)?;
        let (last_view, data) = read_one(data)?;
        (views, last_view, data)
    } else {
        (Vec::new(), 0, data)
    };
    let counts = [nets.len(), plans.len(), still.len(), views.len()];
    let planned = Planned {
        nets: nets.into_iter().collect(),
        last_net,
        plans: plans.into_iter().collect(),
        last_plan,
        zone,
        still: still.into_iter().collect(),
        views: views.into_iter().collect(),
        last_view,
    };
    // None may come twice.
    let whole = [
        planned.nets.len(),
        planned.plans.len(),
        planned.still.len(),
        planned.views.len(),
    ];
    let is_whole = counts == whole;
    match is_whole && is_good(&planned) {
        true => Ok((planned, data)),
        false => Err(Unreadable::Damaged),
    }
}

/// Whether anybody could have said this.
fn is_good(planned: &Planned) -> bool {
    let nets = &planned.nets;
    let mut all_nets = nets.iter();
    let mut plans = planned.plans.iter();
    let mut still = planned.still.iter();
    let mut views = planned.views.iter();
    // A zone that only a newer version knows is no damage.
    !nets.is_empty()
        && planned.zone.len() <= MAX_ZONE
        && all_nets
            .all(|(number, net)| (FIRST..=planned.last_net).contains(number) && net.is_good())
        && plans.all(|(number, plan)| {
            (1..=planned.last_plan).contains(number)
                && plan.check().is_ok()
                && nets.contains_key(&plan.net)
        })
        && views.all(|(number, view)| {
            (1..=planned.last_view).contains(number)
                && view.is_good()
                && nets.contains_key(&view.net)
        })
        && still.all(|(id, one)| id.name.len() <= MAX_NAME && one.lasts <= LONGEST)
}

fn read_one<T: DeserializeOwned>(data: &[u8]) -> Result<(T, &[u8]), Unreadable> {
    postcard::take_from_bytes(data).map_err(|_| Unreadable::Damaged)
}

/// As many of them as have room in so many bytes.
pub fn first(mut still: Stills, room: usize) -> Stills {
    let mut length = bytes(&still);
    while length > room
        && let Some(last) = still.pop_last()
    {
        length -= bytes(&last);
    }
    still
}
