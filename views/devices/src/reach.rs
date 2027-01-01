//! How the AI gets to what the buttons here do.

use evolos_actions::{JobId, Reach, buttons};

use crate::{Action, WifiAct};

buttons!(Action {
    Reach::Inside => Wifi(_);
    Reach::Picture => Close, Back, Show(_), Kind(_), Folder(_), Up(_), AskFolders, Level(_),
        AskTags, Tag(_), Details(_), StepBack, Write(_), Cancel, AllVisits;
    Reach::Action("switch_device") => Switch(..);
    Reach::Action("choose") => Open(_), Remove, Install, AskManager(_), AskRemoveManager(_),
        AskRunThere(_), AskName, EditTags, AddFunction, AskUse, AskNetwork;
    Reach::Job(JobId::ShowUnit) => AskUnit;
    Reach::Job(JobId::FindUnits) => FindUnits;
    Reach::Job(JobId::TakeOver) => AskTakeOver;
    Reach::Job(JobId::AutomationHere) => RunHere;
    Reach::Job(JobId::LeaveUnit) => LeaveUnit;
    Reach::Job(JobId::EndUnit) => EndUnit;
    // They compare digits, give somebody rights, or answer an open question.
    Reach::Person => SameDigits, AskAllow, AskAccess, Allowed(..), Allow(..), Agree,
        Accept, ChangeActive;
    Reach::Missing => AskMore, SaveTags, UseDevice(_),
        UseOutput(_), RepairUse(_), EndUse(_), Join(_),
        Order(_),
        Look(_), AskPair(_), Choose(_), Save,
        RemoveFunction, Updates(_), SeeScreen, Operate;
});

buttons!(WifiAct {
    Reach::Picture => Filter(..), EndFilter, Type;
    Reach::Person => Retype(_), Unlock;
    Reach::Missing => Open, AskGroup, Group(_), Change(_), Remove(_), Move(_), Stop, Choose(_);
});
