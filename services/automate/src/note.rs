//! What is worth a line in the log. It never contains a name.

use core::fmt;
use evolos_protocol::{ControlProblem, DevicesState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// Whether the things can be used, and how many there are.
    Devices(DevicesState, usize),
    /// A person has to agree first. Whether they see the question is up to the chat.
    Waiting,
    /// Measured after a wish.
    Measured(bool),
    /// The device did not do what was wanted.
    NotAsWanted,
    NotSwitched(ControlProblem),
    ChangedElsewhere,
    /// From how many things something was wanted before Automation ran here, and how
    /// many sensors are for something.
    Remembers(usize, usize),
    /// How many values devices measure.
    Sensors(usize),
    /// Somebody said what a sensor is for, and that is saved. How many there are.
    Watches(usize),
    /// What somebody said about a sensor could not be saved.
    NotSaved,
    /// Somebody made, changed or removed a group, and that is saved, or the saved ones
    /// were read. How many there are.
    Groups(usize),
    /// What somebody said about a group could not be saved.
    GroupNotSaved,
    /// The same for nets, and how many plans are in all of them.
    Nets(usize, usize),
    NetNotSaved,
    PlanNotSaved,
    /// How many views of the rooms somebody keeps.
    Views(usize),
    ViewNotSaved,
    /// The plan with this number switches so many outputs on, or off.
    PlanSwitches(u32, bool, usize),
    /// It started, but there is nothing that it may switch.
    PlanCannot(u32),
    /// It has something to tell the person.
    PlanTells(u32),
    /// A device has a new rule, or one less. How many rules devices have from here.
    OnDevices(usize),
    NotOnDevice(ControlProblem),
    /// In how many groups something is open, silent or gone, and a person wants to
    /// hear of it.
    GroupsNeed(usize),
    /// How many sensors need a person now.
    Needs(usize),
    /// What was wanted before is damaged, or another version wrote it.
    CannotRemember,
    /// It is longer than allowed, or there are too many.
    Ignored,
}

impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Note::Devices(DevicesState::Missing, _) => {
                f.write_str("waits for all things of device management")
            }
            Note::Devices(DevicesState::Passive, count) => {
                write!(f, "things: {count}, used by another EvolOS")
            }
            Note::Devices(DevicesState::Active, count) => write!(f, "things: {count}, ready"),
            Note::Waiting => f.write_str("a person has to agree first"),
            Note::Measured(true) => f.write_str("measured on"),
            Note::Measured(false) => f.write_str("measured off"),
            Note::NotAsWanted => f.write_str("measured something else than wanted"),
            Note::NotSwitched(problem) => write!(f, "not switched: {problem:?}"),
            Note::ChangedElsewhere => f.write_str("something was changed elsewhere"),
            Note::Remembers(things, sensors) => {
                write!(f, "knows what was wanted: {things}, and sensors: {sensors}")
            }
            Note::Sensors(count) => write!(f, "sensors: {count}"),
            Note::Watches(count) => write!(f, "watches sensors: {count}"),
            Note::NotSaved => f.write_str("what a sensor is for was not saved"),
            Note::Groups(count) => write!(f, "groups: {count}"),
            Note::GroupNotSaved => f.write_str("a group was not saved"),
            Note::Nets(nets, plans) => write!(f, "nets: {nets}, plans: {plans}"),
            Note::NetNotSaved => f.write_str("a net was not saved"),
            Note::PlanNotSaved => f.write_str("a plan was not saved"),
            Note::Views(count) => write!(f, "views: {count}"),
            Note::ViewNotSaved => f.write_str("a view was not saved"),
            Note::PlanSwitches(plan, true, count) => write!(f, "plan {plan} turns on: {count}"),
            Note::PlanSwitches(plan, false, count) => write!(f, "plan {plan} turns off: {count}"),
            Note::PlanCannot(plan) => write!(f, "plan {plan} may switch nothing"),
            Note::PlanTells(plan) => write!(f, "plan {plan} tells the person"),
            Note::OnDevices(count) => write!(f, "plans that devices carry out: {count}"),
            Note::NotOnDevice(problem) => write!(f, "the device did not take a plan: {problem:?}"),
            Note::GroupsNeed(count) => write!(f, "groups that need a person: {count}"),
            Note::Needs(count) => write!(f, "sensors that need a person: {count}"),
            Note::CannotRemember => f.write_str("cannot read what was wanted"),
            Note::Ignored => f.write_str("ignored a thing"),
        }
    }
}
