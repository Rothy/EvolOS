//! How the AI gets to what the buttons here do.

use evolos_actions::{JobId, Reach, buttons};

use crate::Action;

buttons!(Action {
    Reach::Picture => Close, Details;
    Reach::Job(JobId::StopAnalysis) => Stop;
    Reach::Job(JobId::GoOnAnalysis) => ChooseModel, Begin, Again, ProbeAgain, LookAtSpare, Look;
    Reach::Job(JobId::MakeHelper) => MakeHelper;
    Reach::Job(JobId::OtherHelper) => OtherHelper;
    Reach::Job(JobId::ForgetAnalysis) => Clear;
    // They say what the person saw, heard or can do, give something away, such as what a device
    // says about itself, or answer which device counts.
    Reach::Person => Take, Replace, Keep, Show(_), CannotShow, Choose(_), Done, DidNotWork, HeardNothing,
        CannotReach, NoBoard, NothingAppears, CannotConnect, WantToShare, Share;
});
