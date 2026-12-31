//! How the AI gets to what the buttons here do.

use evolos_actions::{Reach, buttons};

use crate::Action;

buttons!(Action {
    Reach::Picture => Close, Done, Write, Send, ShowWork;
    // They agree to a driver, or say what the person saw.
    Reach::Person => Yes, Works, DoesNotWork;
    Reach::Missing => ChooseModel, Replace, Keep, StartOver, GoOn, OpenCamera, Stop;
});
