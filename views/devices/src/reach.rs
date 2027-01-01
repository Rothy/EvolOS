//! How the AI gets to what the buttons here do.

use evolos_actions::{JobId, Reach, buttons};

use crate::{Action, WifiAct};

buttons!(Action {
    Reach::Inside => Wifi(_);
    Reach::Picture => Close, Back, Show(_), Kind(_), Folder(_), Up(_), AskFolders, Level(_),
        AskTags, Tag(_), Details(_), StepBack, Write(_), Cancel, AllVisits;
    Reach::Action("switch_device") => Switch(..);
    Reach::Action("choose") => Open(_), Remove, Install, AskManager(_), AskRemoveManager(_),
        AskRunThere(_), AskName, EditTags, AddFunction, AskUse, AskNetwork,
        Updates(_), EndUse(_), RepairUse(_);
    Reach::Job(JobId::ShowUnit) => AskUnit;
    Reach::Job(JobId::FindUnits) => FindUnits;
    Reach::Job(JobId::TakeOver) => AskTakeOver;
    Reach::Job(JobId::AutomationHere) => RunHere;
    Reach::Job(JobId::LeaveUnit) => LeaveUnit;
    Reach::Job(JobId::EndUnit) => EndUnit;
    Reach::Job(JobId::PairUsb) => AskPair(_);
    Reach::Job(JobId::LookAtUsb) => Look(_);
    // They compare digits, give somebody rights, or answer an open question.
    Reach::Person => SameDigits, AskAllow, AskAccess, Allowed(..), Allow(..), Agree,
        Accept, ChangeActive;
    Reach::Job(JobId::TagDevices) => AskMore;
    Reach::Missing => SaveTags, UseDevice(_),
        UseOutput(_), Join(_),
        Order(_),
        Choose(_), Save,
        RemoveFunction, SeeScreen, Operate;
});

buttons!(WifiAct {
    Reach::Picture => Filter(..), EndFilter, Type;
    Reach::Person => Retype(_), Unlock;
    Reach::Job(JobId::ShowDevicesWifi) => Open;
    Reach::Job(JobId::ChangeDevicesWifi) => Change(_);
    Reach::Job(JobId::GroupWifi) => AskGroup;
    Reach::Job(JobId::RemoveDevicesWifi) => Remove(_);
    Reach::Job(JobId::MoveDevices) => Move(_);
    Reach::Job(JobId::StopMoving) => Stop;
    Reach::Missing => Group(_), Choose(_);
});
