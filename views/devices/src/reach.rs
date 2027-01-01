//! How the AI gets to what the buttons here do.

use evolos_actions::{JobId, Reach, buttons};

use crate::{Action, WifiAct, setup::Choose};

buttons!(Action {
    Reach::Inside => Wifi(_);
    Reach::Picture => Close, Back, Show(_), Kind(_), Folder(_), Up(_), AskFolders, Level(_),
        AskTags, Tag(_), StepBack, Write(_), Cancel, AllVisits;
    Reach::Action("switch_device") => Switch(..);
    Reach::Action("choose") => Open(_), Remove, Install, AskManager(_), AskRemoveManager(_),
        AskRunThere(_), AskName, EditTags, AddFunction, Details(_), AskUse, UseDevice(_),
        UseOutput(_), AskNetwork,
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
    // They keep what the dialog says, and a model can have written it there.
    Reach::Person => SaveTags, Save;
    // They know what it can do, and nothing asks once more before it is removed. The AI opens
    // the dialog.
    Reach::Person => Choose(Choose::Harm(_)), RemoveFunction;
    Reach::Action("choose") => Choose(_);
    Reach::Missing => Join(_), Order(_), SeeScreen, Operate;
});

buttons!(WifiAct {
    Reach::Picture => Filter(..), EndFilter, Type;
    Reach::Person => Retype(_), Unlock;
    Reach::Job(JobId::ShowDevicesWifi) => Open;
    Reach::Job(JobId::ChangeDevicesWifi) => Change(_), Choose(_);
    Reach::Job(JobId::GroupWifi) => AskGroup, Group(_);
    Reach::Job(JobId::RemoveDevicesWifi) => Remove(_);
    Reach::Job(JobId::MoveDevices) => Move(_);
    Reach::Job(JobId::StopMoving) => Stop;
});
