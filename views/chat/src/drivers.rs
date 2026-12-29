//! Starts the drivers that a person keeps, each with its device. The manager
//! gives them their cells.

use alloc::vec::Vec;
use evolos_devices_view::{DriverState, KeptDriver};
use evolos_driver_files::{SharedDriver, is_camera};
use evolos_protocol::{
    CellState, DRIVER_CELLS, DeviceIds, Paper, Step, ToManager, TriedDevice, UsbDevice,
};
use evolos_setup::hardware::{OwnDriver, Undriven};
use evolos_workshop_view::Action as Change;

use crate::{
    app::{App, Effect},
    share::Share,
};

pub(crate) const CANNOT_SAVE: &str =
    "EvolOS cannot save anything now. Your driver lasts until you switch this PC off.";

#[derive(Default)]
pub(crate) struct Drivers {
    /// One for each cell.
    runs: [Option<Run>; DRIVER_CELLS.len()],
    /// The place of the device that the workshop tries a driver with.
    pub(crate) trial: Option<Vec<u8>>,
}

struct Run {
    place: Vec<u8>,
    ids: DeviceIds,
    state: DriverState,
}

impl Drivers {
    fn at(&self, place: &[u8]) -> Option<&Run> {
        let mut runs = self.runs.iter().flatten();
        runs.find(|run| run.place == place)
    }

    /// Forgets what these devices had. The manager ends it by itself.
    fn forget(&mut self, is_over: impl Fn(&Run) -> bool) {
        for run in &mut self.runs {
            run.take_if(|run| is_over(run));
        }
    }

    pub(crate) fn forget_ids(&mut self, ids: DeviceIds) {
        self.forget(|run| run.ids == ids);
    }

    pub(crate) fn states(&self, ids: DeviceIds) -> impl Iterator<Item = DriverState> {
        let runs = self.runs.iter().flatten();
        runs.filter(move |run| run.ids == ids).map(|run| run.state)
    }

    pub(crate) fn begin_trial(&mut self, place: &[u8]) {
        self.forget(|run| run.place == place);
        self.trial = Some(place.into());
    }
}

impl App {
    /// Each device without a driver of EvolOS gets the one that the person keeps.
    pub(crate) fn start_drivers(&mut self) {
        for device in self.devices.all_unused() {
            let is_served = self.drivers.trial.as_ref() == Some(&device.place)
                || self.drivers.at(&device.place).is_some();
            let Some(driver) = self.kept.driver_for(device.ids()).filter(|_| !is_served) else {
                continue;
            };
            let mut runs = self.drivers.runs.iter_mut().zip(0..);
            let Some((run, number)) = runs.find(|(run, _)| run.is_none()) else {
                break;
            };
            *run = Some(Run {
                place: device.place.clone(),
                ids: device.ids(),
                state: DriverState::Starting,
            });
            self.effects.push(Effect::Run {
                number,
                place: device.place.clone(),
                program: self
                    .listed
                    .tried_program(device.ids())
                    .unwrap_or(&driver.program)
                    .clone(),
            });
        }
        self.check_newer();
        self.show_drivers();
    }

    pub(crate) fn show_drivers(&mut self) {
        let state = |device: &UsbDevice| {
            self.kept.driver_for(device.ids())?;
            if self.drivers.trial.as_ref() == Some(&device.place) {
                return Some(match self.workshop.step() {
                    Step::Works => DriverState::Running,
                    _ => DriverState::OnTrial,
                });
            }
            let run = self.drivers.at(&device.place);
            Some(run.map_or(DriverState::Waiting, |run| run.state))
        };
        let states: Vec<_> = self.devices.all_unused().iter().map(state).collect();
        let undriven = self.devices.all_unused().iter().zip(&states);
        let undriven = undriven.map(|(device, state)| Undriven {
            port: device.port(),
            own_driver: state.map(|state| match state {
                DriverState::Running => OwnDriver::Runs,
                _ => OwnDriver::Stands,
            }),
        });
        self.setup.undriven(undriven.collect());
        let kept = self.kept.drivers().iter();
        let kept = kept.map(|it| KeptDriver {
            device: it.driver.device.clone(),
            is_camera: is_camera(&it.driver.program),
            origin: it.origin.clone(),
            note: it.share.as_ref().and_then(Share::note),
            share: self.driver_button(it.ids()),
        });
        let kept = kept.collect();
        self.devices.show_drivers(kept, states);
    }

    /// All devices are known now.
    pub(crate) fn devices_without_driver(&mut self) {
        self.devices.all_arrived();
        let all = self.devices.all_unused();
        self.drivers.forget(|run| {
            let is_there = |it: &UsbDevice| it.place == run.place && it.ids() == run.ids;
            // A driver also ends when its device is unplugged for a moment.
            run.state == DriverState::Ended || !all.iter().any(is_there)
        });
        self.start_drivers();
    }

    pub(crate) fn driver_cell(&mut self, name: &str, state: CellState) {
        let Some(number) = DRIVER_CELLS.iter().position(|cell| *cell == name) else {
            return;
        };
        if let Some(run) = &mut self.drivers.runs[number] {
            let state = match state {
                CellState::Running => DriverState::Running,
                CellState::Failed => DriverState::Failed,
                _ => DriverState::Ended,
            };
            let ids = run.ids;
            let is_tried = self.listed.tried_program(ids).is_some();
            if is_tried && run.state == DriverState::Starting && state == DriverState::Ended {
                // That was the old version, which makes room for the new one.
                return;
            }
            run.state = state;
            self.show_drivers();
            self.newer_changed(ids, state);
        }
    }

    /// The person said that the driver on trial works.
    pub(crate) fn keep_driver(&mut self) {
        let device = self.workshop.device();
        let ids = device.ids();
        let paper = |paper| self.workshop.paper(paper).into();
        let driver = SharedDriver {
            device: TriedDevice {
                bus: ids.bus,
                vendor: device.vendor,
                product: device.product,
                name: device.name.clone(),
                works: true,
            },
            documents: paper(Paper::Files),
            description: paper(Paper::Description),
            guesses: paper(Paper::Guesses),
            program: paper(Paper::Program),
        };
        self.kept.keep_driver(driver);
        self.save_views();
        if self.kept.cannot_save() {
            self.hint = Some((CANNOT_SAVE.into(), true));
        }
        self.start_drivers();
        self.offer_driver(ids);
    }

    pub(crate) fn remove_driver(&mut self, wanted: DeviceIds) {
        let is_open = self.workshop.device().ids() == wanted;
        if is_open && self.workshop.step() == Step::Works {
            self.workshop.act(Change::Stop);
        }
        self.kept.remove_driver(wanted);
        self.save_views();
        for (run, number) in self.drivers.runs.iter_mut().zip(0..) {
            if run.take_if(|run| run.ids == wanted).is_some() {
                let stop = ToManager::StopDriver { number };
                self.effects.push(Effect::Manager(stop));
            }
        }
        self.start_drivers();
    }

    /// Whether this cell has a driver that the person keeps.
    pub(crate) fn restart_driver(&mut self, cell: usize) -> bool {
        let name = self.cells.get(cell).map(|cell| cell.name.as_str());
        let number = DRIVER_CELLS.iter().position(|cell| Some(*cell) == name);
        let run = number.and_then(|number| self.drivers.runs[number].take());
        self.start_drivers();
        run.is_some()
    }

    /// The way from Setup to the driver of a device.
    pub(crate) fn open_driver(&mut self, index: usize) {
        let Some(device) = self.devices.without_driver(index) else {
            return;
        };
        let ids = device.ids();
        let has_own = self.kept.driver_for(ids).is_some();
        if device.is_camera() && !has_own {
            self.open_camera(device.clone());
        } else if has_own || self.devices.has_offer(ids) {
            self.show_devices("");
        } else {
            self.open_workshop(device.clone());
        }
    }

    /// After it crashed or ended.
    pub(crate) fn start_driver_again(&mut self, index: usize) {
        if let Some(device) = self.devices.without_driver(index) {
            self.drivers.forget(|run| run.place == device.place);
        }
        self.start_drivers();
    }
}

#[cfg(test)]
pub(crate) mod tests;
