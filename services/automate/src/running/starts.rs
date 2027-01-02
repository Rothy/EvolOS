//! What is known about the contacts and the values that start plans.

use core::time::Duration;
use evolos_protocol::{PlanStart, Side, ThingId};

use super::{OLD, One, Running};

pub(super) struct Contact {
    pub(super) on: bool,
    /// When it was measured.
    pub(super) at: Duration,
    /// Since when nobody knows it any more.
    pub(super) lost: Option<Duration>,
}

pub(super) struct Value {
    pub(super) thousandths: i32,
    pub(super) at: Duration,
}

/// What is known about the start of a plan that is not a time.
pub(super) enum Known {
    /// Whether it is that way.
    Is(bool),
    /// Nobody knows it since then.
    NotSince(Duration),
    /// Nobody knew it yet.
    Never,
}

/// In thousandths. So far has a value to go back before it is not beyond its limit any more.
pub fn margin(limit: i32) -> u32 {
    (limit.unsigned_abs() / 50).max(200)
}

impl One {
    /// Takes the newest value. True if it just went beyond the limit.
    pub(super) fn compare(&mut self, value: i32) -> bool {
        let PlanStart::Value {
            side, at: limit, ..
        } = &self.plan.start
        else {
            return false;
        };
        let (value, at) = (i64::from(value), i64::from(*limit));
        let margin = i64::from(margin(*limit));
        let (is_beyond, is_back) = match side {
            Side::Above => (value > at, value <= at - margin),
            Side::Below => (value < at, value >= at + margin),
        };
        let before = self.is_beyond.or(self.hold.applied);
        let is_beyond = is_beyond || !is_back && before == Some(true);
        self.is_beyond.replace(is_beyond) == Some(false) && is_beyond
    }
}

impl Running {
    /// `on` is `None` if nobody knows it now, and `measured` as in
    /// [`evolos_protocol::DeviceThing::measured`]. The first state is only learned and starts
    /// nothing, also after [`OLD`] without one.
    pub fn contact(
        &mut self,
        id: &ThingId,
        on: Option<bool>,
        measured: Option<Duration>,
        now: Duration,
    ) {
        let known = self.contacts.get_mut(id);
        let Some(on) = on else {
            if let Some(known) = known {
                known.lost.get_or_insert(now);
            }
            return;
        };
        // Another EvolOS can have said the time, so it may not lie in the future.
        let at = measured.map_or(now, |at| at.min(now));
        let is_old = measured.is_some() && now.saturating_sub(at) >= OLD;
        // Nobody knows when it changed, and that can have been long ago.
        let is_learned = known.as_ref().is_none_or(|known| {
            let lost = known.lost;
            lost.is_some_and(|lost| now.saturating_sub(lost) >= OLD)
        });
        // The same measurement again, or an older one.
        let is_known = known.is_some_and(|known| {
            let is_known = measured.is_some() && at <= known.at;
            if is_known && known.on == on {
                known.lost = None;
            }
            is_known
        });
        if is_learned {
            self.begin_anew(
                |start| matches!(start, PlanStart::Contact { thing, .. } if thing == id),
            );
        }
        if is_known || is_old {
            return;
        }
        let lost = None;
        let before = self.contacts.insert(id.clone(), Contact { on, at, lost });
        if is_learned || before.is_none_or(|before| before.on == on) {
            return;
        }
        for (number, one) in &self.plans {
            if let PlanStart::Contact { thing, on: wanted } = &one.plan.start
                && (thing, *wanted) == (id, on)
            {
                self.begun.insert(*number);
            }
        }
    }

    /// It does not exist any more, or is something else now.
    pub fn forget_contact(&mut self, id: &ThingId) {
        self.contacts.remove(id);
    }

    pub fn value(
        &mut self,
        id: &ThingId,
        thousandths: i32,
        measured: Option<Duration>,
        now: Duration,
    ) {
        let at = measured.map_or(now, |at| at.min(now));
        let is_known = |known: &Value| measured.is_some() && at <= known.at;
        if now.saturating_sub(at) >= OLD || self.values.get(id).is_some_and(is_known) {
            return;
        }
        let before = self.values.insert(id.clone(), Value { thousandths, at });
        if before.is_none_or(|before| now >= before.at + OLD) {
            self.begin_anew(
                |start| matches!(start, PlanStart::Value { sensor, .. } if sensor == id),
            );
        }
        for (number, one) in &mut self.plans {
            if matches!(&one.plan.start, PlanStart::Value { sensor, .. } if sensor == id)
                && one.compare(thousandths)
            {
                self.begun.insert(*number);
            }
        }
    }

    pub fn forget_value(&mut self, id: &ThingId) {
        self.values.remove(id);
    }

    /// Nothing else says that a value got old.
    pub(super) fn values_get_old(&self, now: Duration) -> Option<Duration> {
        let sensors = self.plans.values().filter_map(|one| match &one.plan.start {
            PlanStart::Value { sensor, .. } => self.values.get(sensor),
            _ => None,
        });
        let old = sensors.map(|value| value.at + OLD);
        old.filter(|at| *at > now).min()
    }

    pub(super) fn known(&self, number: u32, now: Duration) -> Known {
        let Some(one) = self.plans.get(&number) else {
            return Known::Never;
        };
        match &one.plan.start {
            PlanStart::At { .. } | PlanStart::Once { .. } | PlanStart::Sun { .. } => Known::Never,
            PlanStart::Contact { thing, on } => match self.contacts.get(thing) {
                Some(Contact { lost: Some(at), .. }) => Known::NotSince(*at),
                Some(contact) => Known::Is(contact.on == *on),
                None => Known::Never,
            },
            PlanStart::Value { sensor, .. } => match (self.values.get(sensor), one.is_beyond) {
                (Some(value), _) if now >= value.at + OLD => Known::NotSince(value.at),
                (Some(_), Some(is_beyond)) => Known::Is(is_beyond),
                _ => Known::Never,
            },
        }
    }

    /// Whether the value that starts it was measured not long ago.
    pub fn knows_value(&self, sensor: &ThingId, now: Duration) -> bool {
        let value = self.values.get(sensor);
        value.is_some_and(|value| now < value.at + OLD)
    }
}
