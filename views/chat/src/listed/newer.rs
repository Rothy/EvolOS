//! A newer version of a kept driver from the list. The old one stays on the
//! stick until the new one has run for a while.

use alloc::{format, string::String};
use core::{mem, time::Duration};
use evolos_devices_view::{DriverState, Origin};
use evolos_driver_files::SharedDriver;
use evolos_protocol::ListedDriver;

use super::{ListedDrivers, State};
use crate::{
    app::{App, View},
    kept::Ids,
};

/// A driver that does not fit its device fails at its first questions to it.
const PROOF: Duration = Duration::from_secs(10);

pub(super) struct Trial {
    pub offer: ListedDriver,
    driver: SharedDriver,
    /// When it last began to run.
    since: Option<Duration>,
}

impl Trial {
    fn ids(&self) -> Ids {
        (self.offer.vendor, self.offer.product)
    }
}

impl ListedDrivers {
    fn trial(&self) -> Option<&Trial> {
        match &self.state {
            State::Trying(trial) => Some(trial),
            _ => None,
        }
    }

    /// What runs instead of the kept program.
    pub(crate) fn tried_program(&self, ids: Ids) -> Option<&String> {
        let trial = self.trial().filter(|trial| trial.ids() == ids)?;
        Some(&trial.driver.program)
    }
}

impl App {
    pub(super) fn try_newer(&mut self, offer: ListedDriver, driver: SharedDriver) {
        let ids = (offer.vendor, offer.product);
        self.listed.state = State::Trying(Trial {
            offer,
            driver,
            since: None,
        });
        self.start_with(ids);
    }

    fn start_with(&mut self, ids: Ids) {
        self.drivers.forget_ids(ids);
        self.start_drivers();
        self.show_listed();
    }

    /// The cell of a driver for these numbers changed.
    pub(crate) fn newer_changed(&mut self, ids: Ids, state: DriverState) {
        let now = self.now;
        match &mut self.listed.state {
            State::Trying(trial) if trial.ids() == ids => match state {
                DriverState::Running => trial.since = Some(now),
                DriverState::Failed | DriverState::Ended => self.go_back(),
                _ => {}
            },
            _ => {}
        }
    }

    fn go_back(&mut self) {
        let State::Trying(trial) = mem::take(&mut self.listed.state) else {
            return;
        };
        let ids = trial.ids();
        if self.view != View::Devices
            && let Some(old) = self.kept.origin_of(ids)
        {
            let (new, old) = (trial.offer.version, old.version);
            let text = format!(
                "Version {new} of the driver did not keep running, so version {old} is back."
            );
            self.hint = Some((text, true));
        }
        self.listed.state = State::WentBack(trial.offer);
        self.start_with(ids);
    }

    /// Keeps the new version once it has run long enough.
    pub(crate) fn check_newer(&mut self) {
        let Some(trial) = self.listed.trial() else {
            return;
        };
        let ids = trial.ids();
        let is_over = self.drivers.states(ids).next().is_none();
        let mut states = self.drivers.states(ids);
        let all_run = states.all(|state| state == DriverState::Running);
        drop(states);
        let is_proved = all_run && self.rest_of_newer() == Some(Duration::ZERO);
        if !is_over && !is_proved {
            return;
        }
        let State::Trying(trial) = mem::replace(&mut self.listed.state, State::Done) else {
            return;
        };
        // Meanwhile the person can have removed the old one or built another.
        let mut old = self.kept.origin_of(ids).into_iter();
        if !is_over && old.any(|old| old.is_older_than(&trial.offer)) {
            let origin = Origin {
                publisher: trial.offer.publisher,
                version: trial.offer.version,
            };
            self.keep_listed(trial.driver, origin);
            self.show_drivers();
        }
        self.show_listed();
    }

    pub(crate) fn rest_of_newer(&self) -> Option<Duration> {
        let since = self.listed.trial()?.since?;
        Some(PROOF.saturating_sub(self.now.saturating_sub(since)))
    }
}

#[cfg(test)]
mod tests;
