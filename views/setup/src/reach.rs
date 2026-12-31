//! How the AI gets to what the buttons here do.

use evolos_actions::{Reach, buttons};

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
    Reach::Missing => Open(_), CheckTime, Load(_), Recommended, StopLoading, Next(_), Remove(_),
        UseModel(_), RemoveModel(_), UseThisPc, LookAgain, Update(_), FindUpdate, InstallUpdate,
        StopUpdate, TrySound, Install(_), Build(_), StartAgain(_), LookForDriver(_),
        LoadDriver(_), RemoveDriver(_), ChooseWifi(_), LookForWifi, LeaveWifi, Part(_);
});
