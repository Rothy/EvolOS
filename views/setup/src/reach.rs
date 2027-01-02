//! How the AI gets to what the buttons here do.

use evolos_actions::{JobId, Reach, SettingId, buttons};

use crate::Action;

buttons!(Action {
    Reach::Inside => Run(_);
    Reach::Picture => Finish, Close, Write(_), AllZones, Show(_), Cancel;
    Reach::Action("set_time_zone") => Zone(_);
    Reach::Action("check_network") => CheckNetwork;
    Reach::Action("find_models") => FindOnComputer;
    Reach::Action("show_camera") => OpenCamera(_);
    // A passphrase, a password, or a right for somebody.
    Reach::Person => Unlock, JoinWifi, MakeKeys, CopyKeys, Share(..), ShareDriver(_), Agree;
    Reach::Action("open_page") => Open(_), LookForWifi;
    Reach::Setting(SettingId::Updates) => Update(_);
    Reach::Job(JobId::CheckClock) => CheckTime;
    Reach::Job(JobId::TestSound) => TrySound;
    Reach::Job(JobId::FindUpdate) => FindUpdate;
    Reach::Job(JobId::InstallUpdate) => InstallUpdate;
    Reach::Job(JobId::StopUpdate) => StopUpdate;
    Reach::Job(JobId::LeaveWifi) => LeaveWifi;
    Reach::Job(JobId::GetModel) => Recommended;
    Reach::Job(JobId::StopModel) => StopLoading;
    Reach::Job(JobId::OnlyThisPc) => UseThisPc;
    Reach::Action("choose") => Load(_), Next(_), Remove(_), UseModel(_), RemoveModel(_),
        ChooseWifi(_), Build(_), StartAgain(_), LookForDriver(_), LoadDriver(_), RemoveDriver(_);
    Reach::Job(JobId::LookForModels) => LookAgain;
    Reach::Missing => Install(_), Part(_);
});
