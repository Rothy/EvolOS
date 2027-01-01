//! How the AI gets to what the buttons here do.

use evolos_actions::{Reach, buttons};

use crate::{Action, WifiAct};

buttons!(Action {
    Reach::Inside => Wifi(_);
    Reach::Picture => Close, Back, Show(_), Kind(_), Folder(_), Up(_), AskFolders, Level(_),
        AskTags, Tag(_), Details(_), StepBack, Write(_), Cancel, AllVisits;
    Reach::Action("switch_device") => Switch(..);
    Reach::Action("choose") => Open(_), Remove, Install, AskManager(_), AskRemoveManager(_),
        AskRunThere(_);
    // They compare digits, give somebody rights, or answer an open question.
    Reach::Person => SameDigits, AskAllow, AskAccess, Allowed(..), Allow(..), Agree;
    Reach::Missing => AskMore, EditTags, SaveTags, AddFunction, AskUse, UseDevice(_),
        UseOutput(_), RepairUse(_), EndUse(_), AskUnit, EndUnit, FindUnits, Join(_),
        LeaveUnit, Order(_), AskTakeOver, ChangeActive,
        RunHere, AskName, AskNetwork, Look(_), AskPair(_), Choose(_), Save,
        RemoveFunction, Updates(_), Accept, SeeScreen, Operate;
});

buttons!(WifiAct {
    Reach::Picture => Filter(..), EndFilter, Type;
    Reach::Person => Retype(_), Unlock;
    Reach::Missing => Open, AskGroup, Group(_), Change(_), Remove(_), Move(_), Stop, Choose(_);
});
