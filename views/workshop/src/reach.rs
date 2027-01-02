//! How the AI gets to what the buttons here do.

use evolos_actions::{JobId, Reach, buttons};

use crate::Action;

buttons!(Action {
    Reach::Picture => Close, Done, Write, Send, ShowWork;
    Reach::Action("show_camera") => OpenCamera;
    Reach::Job(JobId::StopDriver) => Stop;
    Reach::Job(JobId::GoOnDriver) => GoOn, ChooseModel;
    Reach::Job(JobId::DriverAgain) => StartOver;
    // They agree to a driver, say what the person saw, or answer which device counts.
    Reach::Person => Yes, Works, DoesNotWork, Replace, Keep;
});
