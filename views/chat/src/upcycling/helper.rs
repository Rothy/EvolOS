//! Lends a device at USB to the analysis, only while a person sees the page
//! for it.

use alloc::{string::String, vec::Vec};
use evolos_analysis_view::{Action as Change, Spare};
use evolos_protocol::{
    BoardProblem, BoardStep, DevicesEvent, DevicesRequest, PluggedState, Probe, Probed,
};

use crate::app::{App, Effect};

/// The one chip that can measure so far.
const MEASURES: &str = "ESP32-C3";
/// EvolOS Embedded needs so many bytes.
const MEMORY: u32 = 4 << 20;

#[derive(Default)]
pub(crate) struct Helpers {
    /// Everything at USB that can measure.
    all: Vec<Plugged>,
    /// Everything else there.
    spares: Vec<(u32, Spare)>,
    /// The board that becomes a helper, and the number of this order.
    installing: Option<(u32, u32)>,
    /// Which of them helps.
    port: Option<u32>,
    running: Option<Running>,
    /// Numbers of orders, so that a late answer counts for nothing.
    number: u32,
}

struct Plugged {
    port: u32,
    name: String,
}

struct Running {
    id: u32,
    port: u32,
    probe: Probe,
    has_failed: bool,
}

impl App {
    /// Whether this was only for the analysis.
    pub(crate) fn note_helper(&mut self, event: &DevicesEvent) -> bool {
        match event {
            DevicesEvent::Plugged(plugged) => {
                let port = plugged.port;
                self.helpers.forget(port);
                match &plugged.state {
                    PluggedState::Embedded { name, chip, .. } if chip == MEASURES => {
                        let name = if name.is_empty() { chip } else { name };
                        let name = name.clone();
                        self.helpers.all.push(Plugged { port, name });
                    }
                    state => self.helpers.spares.push((port, spare(state))),
                }
                self.choose_helper();
            }
            DevicesEvent::Unplugged(port) => {
                self.helpers.forget(*port);
                self.choose_helper();
            }
            DevicesEvent::Installing { id, step } => {
                if let Some((_, port)) = self.helpers.installing.filter(|(one, _)| one == id) {
                    self.install_step(port, *step);
                }
                return true;
            }
            DevicesEvent::Probed { id, probed } => {
                if let Some(running) = self.helpers.running.as_mut().filter(|it| it.id == *id) {
                    running.has_failed |= matches!(probed, Probed::Failed(_));
                    self.analysis.probed(probed.clone());
                }
                return true;
            }
            _ => {}
        }
        false
    }

    /// Keeps the one that helps as long as it is there.
    fn choose_helper(&mut self) {
        let helpers = &mut self.helpers;
        let is_there = |port: u32| helpers.all.iter().any(|one| one.port == port);
        if helpers.port.is_some_and(is_there) {
            return self.show_helper(false);
        }
        helpers.port = helpers.all.first().map(|one| one.port);
        self.show_helper(true);
    }

    fn show_helper(&mut self, is_new: bool) {
        let helpers = &self.helpers;
        let chosen = helpers
            .all
            .iter()
            .find(|one| Some(one.port) == helpers.port);
        let name = chosen.map(|one| one.name.clone());
        self.analysis
            .set_helper(name, helpers.all.len() > 1, is_new);
        let spare = helpers.best_spare().map(|(_, spare)| spare.clone());
        self.analysis.set_spare(spare);
    }

    fn install_step(&mut self, port: u32, step: BoardStep) {
        if matches!(step, BoardStep::Done | BoardStep::Failed(_)) {
            self.helpers.installing = None;
            // It can measure now, or a person tries it again.
            if self.helpers.port == Some(port) {
                self.helpers.running = None;
                self.show_helper(true);
            }
        }
        self.analysis.set_step(Some(step));
    }

    /// A person agreed that a board gets EvolOS Embedded.
    fn make_helper(&mut self) {
        let helpers = &mut self.helpers;
        let spare = || helpers.best_spare().map(|(port, _)| *port);
        let Some(port) = helpers.port.or_else(spare) else {
            return;
        };
        if helpers.installing.is_some() {
            return;
        }
        helpers.number = helpers.number.wrapping_add(1);
        let id = helpers.number;
        helpers.installing = Some((id, port));
        self.analysis
            .set_step(Some(BoardStep::Writing { percent: 0 }));
        self.effects
            .push(Effect::Devices(DevicesRequest::Install { id, port }));
    }

    /// The service of the devices is gone, and all ports with it.
    pub(crate) fn helpers_lost(&mut self) {
        self.helpers.all.clear();
        self.helpers.spares.clear();
        self.helpers.running = None;
        if self.helpers.installing.take().is_some() {
            self.analysis
                .set_step(Some(BoardStep::Failed(BoardProblem::Stopped)));
        }
        self.choose_helper();
    }

    pub(crate) fn change_helper(&mut self, change: Change) {
        match change {
            Change::MakeHelper => return self.make_helper(),
            Change::LookAtSpare => {
                if let Some(&(port, _)) = self.helpers.best_spare() {
                    self.effects
                        .push(Effect::Devices(DevicesRequest::Look { port }));
                }
                return;
            }
            _ => {}
        }
        let helpers = &mut self.helpers;
        if change == Change::OtherHelper {
            let place = helpers
                .all
                .iter()
                .position(|one| Some(one.port) == helpers.port);
            let next = place.map_or(0, |place| place + 1) % helpers.all.len().max(1);
            helpers.port = helpers.all.get(next).map(|one| one.port);
            self.show_helper(true);
        } else if change == Change::ProbeAgain {
            helpers.running = None;
        }
    }

    /// Begins or ends what the person sees now.
    pub(crate) fn use_helper(&mut self) {
        let probe = self
            .analysis
            .wanted_probe()
            .filter(|_| self.is_in_analysis());
        let helpers = &mut self.helpers;
        let probe = probe.filter(|_| helpers.installing.is_none());
        let wanted = probe.zip(helpers.port);
        let running = helpers.running.as_ref();
        if running.map(|it| (it.probe, it.port)) == wanted {
            return;
        }
        if let Some(old) = helpers.running.take()
            && !old.has_failed
        {
            self.effects
                .push(Effect::Devices(DevicesRequest::StopProbe));
        }
        if let Some((probe, port)) = wanted {
            helpers.number = helpers.number.wrapping_add(1);
            let id = helpers.number;
            helpers.running = Some(Running {
                id,
                port,
                probe,
                has_failed: false,
            });
            self.effects
                .push(Effect::Devices(DevicesRequest::Probe { id, port, probe }));
        }
    }
}

impl Helpers {
    fn forget(&mut self, port: u32) {
        self.all.retain(|one| one.port != port);
        self.spares.retain(|(one, _)| *one != port);
    }

    /// The one that is closest to a helper.
    fn best_spare(&self) -> Option<&(u32, Spare)> {
        self.spares.iter().min_by_key(|(_, spare)| match spare {
            Spare::Fits(_) => 0,
            Spare::Looking => 1,
            Spare::Unknown => 2,
            Spare::Unfit(_) => 3,
        })
    }
}

fn spare(state: &PluggedState) -> Spare {
    match state {
        PluggedState::Looking => Spare::Looking,
        PluggedState::Waiting | PluggedState::Silent | PluggedState::Failed => Spare::Unknown,
        PluggedState::OtherVersion => {
            Spare::Fits("EvolOS Embedded in a version that does not fit".into())
        }
        PluggedState::Embedded { chip, .. } => Spare::Unfit(chip.clone()),
        PluggedState::Unsupported(what) => Spare::Unfit(what.clone()),
        PluggedState::Board(board) => {
            let is_open = !board.is_locked && !board.is_encrypted;
            let has_room = board.memory.is_some_and(|memory| memory >= MEMORY);
            if board.chip != MEASURES || !is_open || !has_room {
                return Spare::Unfit(board.chip.clone());
            }
            Spare::Fits(match board.has_firmware {
                Some(false) => String::new(),
                _ if board.firmware.is_empty() => "a program without a name".into(),
                _ => board.firmware.clone(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{View, tests::*},
        share::tests::shows,
    };
    use evolos_device::Voltage;
    use evolos_protocol::{
        AnalysisEvent, AnalysisRequest, AnalysisState, AnalysisStep, Board, Cloud, Plugged,
        ProbeProblem, RemoteModel, Server, keys,
    };

    fn plug(app: &mut App, port: u32, name: &str, chip: &str) {
        app.device(DevicesEvent::Plugged(Plugged {
            port,
            name: "USB".into(),
            state: PluggedState::Embedded {
                name: name.into(),
                chip: chip.into(),
                firmware: "0.9.0".into(),
                id: [1; 6],
            },
        }));
    }

    fn go_to(app: &mut App, step: AnalysisStep) {
        app.analysis(AnalysisEvent::State(AnalysisState {
            step,
            name: "Gateway".into(),
            ..AnalysisState::default()
        }));
    }

    fn measuring() -> App {
        let mut app = started();
        app.setup.models.restore(RemoteModel {
            server: Server::Cloud(Cloud::Claude),
            name: "claude-sonnet".into(),
        });
        write(&mut app, "upcycle\n");
        go_to(&mut app, AnalysisStep::Measure);
        app
    }

    fn orders(app: &mut App) -> Vec<DevicesRequest> {
        let effects = caused(app).into_iter();
        let orders = effects.filter_map(|effect| match effect {
            Effect::Devices(
                request @ (DevicesRequest::Probe { .. } | DevicesRequest::StopProbe),
            ) => Some(request),
            _ => None,
        });
        orders.collect()
    }

    fn probe(id: u32, port: u32, probe: Probe) -> DevicesRequest {
        DevicesRequest::Probe { id, port, probe }
    }

    fn probed(app: &mut App, id: u32, probed: Probed) {
        app.device(DevicesEvent::Probed { id, probed });
    }

    fn volts(millivolts: u16) -> Voltage {
        let (low, mean, high) = (millivolts, millivolts, millivolts);
        Voltage { low, mean, high }
    }

    #[test]
    fn it_measures_only_while_a_person_looks() {
        let mut app = measuring();
        assert_eq!(orders(&mut app), []);
        assert!(shows(&mut app, "helper is missing"));
        plug(&mut app, 7, "", "ESP32-C3");
        assert_eq!(orders(&mut app), [probe(1, 7, Probe::Voltage)]);
        assert_eq!(orders(&mut app), [], "once");
        probed(&mut app, 1, Probed::Voltage(volts(595)));
        assert!(shows(&mut app, "3.3 V"));
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.view, View::Chat);
        assert_eq!(orders(&mut app), [DevicesRequest::StopProbe]);
        write(&mut app, "upcycle\n");
        assert_eq!(orders(&mut app), [probe(2, 7, Probe::Voltage)]);
        probed(&mut app, 1, Probed::Voltage(volts(0)));
        assert!(!shows(&mut app, "0.0 V"), "this one is late");
    }

    #[test]
    fn the_model_gets_only_what_the_person_takes() {
        let mut app = measuring();
        plug(&mut app, 7, "", "ESP32-C3");
        caused(&mut app);
        probed(&mut app, 1, Probed::Voltage(volts(595)));
        assert!(
            !caused(&mut app)
                .iter()
                .any(|it| matches!(it, Effect::Analysis(_)))
        );
        app.change_analysis(Change::Take);
        let measured = Effect::Analysis(AnalysisRequest::Measured(volts(595)));
        assert!(caused(&mut app).contains(&measured));

        go_to(&mut app, AnalysisStep::Listen);
        assert_eq!(
            orders(&mut app),
            [DevicesRequest::StopProbe, probe(2, 7, Probe::Listen)]
        );
        probed(&mut app, 2, Probed::Listening);
        for text in ["Boot 1", ".0\nready"] {
            let heard = Probed::Heard {
                speed: 115_200,
                text: text.into(),
                is_unclear: false,
            };
            probed(&mut app, 2, heard);
        }
        assert!(shows(&mut app, "Boot 1.0") && shows(&mut app, "passwords"));
        assert!(
            !caused(&mut app)
                .iter()
                .any(|it| matches!(it, Effect::Analysis(_)))
        );
        app.change_analysis(Change::Take);
        let heard = Effect::Analysis(AnalysisRequest::Heard {
            speed: 115_200,
            text: "Boot 1.0\nready".into(),
            last: true,
        });
        assert!(caused(&mut app).contains(&heard));
    }

    fn plug_state(app: &mut App, port: u32, state: PluggedState) {
        let name = "USB".into();
        app.device(DevicesEvent::Plugged(Plugged { port, name, state }));
    }

    fn board(firmware: &str) -> Board {
        Board {
            chip: "ESP32-C3".into(),
            is_supported: true,
            id: None,
            memory: Some(MEMORY),
            is_locked: false,
            is_encrypted: false,
            has_firmware: Some(!firmware.is_empty()),
            firmware: firmware.into(),
        }
    }

    fn step(app: &mut App, id: u32, step: BoardStep) {
        app.device(DevicesEvent::Installing { id, step });
    }

    #[test]
    fn a_new_board_becomes_the_helper_after_a_yes() {
        let mut app = measuring();
        plug_state(&mut app, 7, PluggedState::Waiting);
        assert!(shows(&mut app, "Is this the board"));
        caused(&mut app);
        app.change_analysis(Change::LookAtSpare);
        let look = Effect::Devices(DevicesRequest::Look { port: 7 });
        assert!(caused(&mut app).contains(&look));
        plug_state(&mut app, 7, PluggedState::Board(board("Arduino program")));
        assert!(shows(&mut app, "Arduino program") && shows(&mut app, "brought"));
        let is_install =
            |it: &Effect| matches!(it, Effect::Devices(DevicesRequest::Install { .. }));
        assert!(
            !caused(&mut app).iter().any(is_install),
            "nobody agreed yet"
        );

        app.change_analysis(Change::MakeHelper);
        app.change_analysis(Change::MakeHelper);
        let install = Effect::Devices(DevicesRequest::Install { id: 1, port: 7 });
        let effects = caused(&mut app);
        assert_eq!(
            effects
                .iter()
                .filter(|it| is_install(it))
                .collect::<Vec<_>>(),
            [&install]
        );
        step(&mut app, 1, BoardStep::Writing { percent: 42 });
        assert!(shows(&mut app, "42 %") && !shows(&mut app, "Make it my helper"));
        step(&mut app, 1, BoardStep::Done);
        plug(&mut app, 7, "", "ESP32-C3");
        assert_eq!(orders(&mut app), [probe(2, 7, Probe::Voltage)]);
        assert!(!shows(&mut app, "show devices"), "it is used here");
        press(&mut app, keys::ESCAPE);
        plug(&mut app, 8, "", "ESP32-C3");
        assert!(shows(&mut app, "show devices"));
    }

    #[test]
    fn a_board_can_fail_and_begin_again() {
        let mut app = measuring();
        plug_state(&mut app, 7, PluggedState::Board(board("")));
        assert!(shows(&mut app, "It is empty."));
        app.change_analysis(Change::MakeHelper);
        step(&mut app, 9, BoardStep::Done);
        assert!(shows(&mut app, "0 %"), "another order");
        step(&mut app, 1, BoardStep::Failed(BoardProblem::Unplugged));
        assert!(shows(&mut app, "was unplugged"));
        caused(&mut app);
        app.change_analysis(Change::MakeHelper);
        let install = Effect::Devices(DevicesRequest::Install { id: 2, port: 7 });
        assert!(caused(&mut app).contains(&install));
        app.devices_lost();
        assert!(shows(&mut app, "does not work now") && shows(&mut app, "helper is missing"));

        for change in [
            |board: &mut Board| board.is_locked = true,
            |board: &mut Board| board.memory = Some(MEMORY / 2),
            |board: &mut Board| board.memory = None,
        ] {
            let mut board = board("");
            change(&mut board);
            plug_state(&mut app, 8, PluggedState::Board(board));
            assert!(shows(&mut app, "locked or has too little memory"));
        }
    }

    #[test]
    fn an_old_helper_gets_the_new_version() {
        let mut app = measuring();
        plug(&mut app, 7, "Probe", "ESP32-C3");
        caused(&mut app);
        probed(&mut app, 1, Probed::Failed(ProbeProblem::TooOld));
        assert!(shows(&mut app, "Update the helper"));
        app.change_analysis(Change::MakeHelper);
        let effects = caused(&mut app);
        let install = Effect::Devices(DevicesRequest::Install { id: 2, port: 7 });
        assert!(effects.contains(&install));
        step(&mut app, 2, BoardStep::Done);
        plug(&mut app, 7, "Probe", "ESP32-C3");
        assert_eq!(orders(&mut app), [probe(3, 7, Probe::Voltage)]);
    }

    #[test]
    fn a_failure_waits_for_the_person() {
        let mut app = measuring();
        plug(&mut app, 7, "", "ESP32-C3");
        caused(&mut app);
        probed(&mut app, 1, Probed::Failed(ProbeProblem::Silent));
        assert!(shows(&mut app, "does not answer"));
        assert_eq!(orders(&mut app), []);
        app.change_analysis(Change::ProbeAgain);
        assert_eq!(orders(&mut app), [probe(2, 7, Probe::Voltage)]);
        app.device(DevicesEvent::Unplugged(7));
        assert_eq!(orders(&mut app), [DevicesRequest::StopProbe]);
        assert!(shows(&mut app, "helper is missing"));
    }

    #[test]
    fn the_right_device_helps_and_a_person_can_choose() {
        let mut app = measuring();
        plug(&mut app, 2, "Pump", "ESP32");
        assert_eq!(orders(&mut app), []);
        assert!(shows(&mut app, "Its chip is the ESP32."));
        plug(&mut app, 3, "Lamp", "ESP32-C3");
        assert_eq!(orders(&mut app), [probe(1, 3, Probe::Voltage)]);
        plug(&mut app, 4, "Probe", "ESP32-C3");
        assert_eq!(orders(&mut app), [], "nobody takes the wire away");
        app.change_analysis(Change::OtherHelper);
        assert_eq!(
            orders(&mut app),
            [DevicesRequest::StopProbe, probe(2, 4, Probe::Voltage)]
        );
        assert!(shows(&mut app, "Probe"));
        app.devices_lost();
        plug(&mut app, 5, "Lamp", "ESP32-C3");
        assert!(orders(&mut app).contains(&probe(3, 5, Probe::Voltage)));
    }
}
