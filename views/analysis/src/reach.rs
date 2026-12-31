//! How the AI gets to what the buttons here do.

use evolos_actions::{Reach, buttons};

use crate::Action;

buttons!(Action {
    Reach::Picture => Close, Details;
    // They say what the person saw, heard or can do, or give something away.
    Reach::Person => Show(_), CannotShow, Choose(_), Done, DidNotWork, HeardNothing,
        CannotReach, NoBoard, NothingAppears, CannotConnect, WantToShare, Share;
    Reach::Missing => ChooseModel, Begin, Replace, Keep, Look, Take, OtherHelper, ProbeAgain,
        MakeHelper, LookAtSpare, Again, Stop, Clear;
});
