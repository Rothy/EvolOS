//! How the AI gets to what the buttons here do.

use evolos_actions::{Reach, buttons};

use crate::{
    Action, GroupStep,
    net::{DraftStep, EditStep, Step},
};

buttons!(Action {
    Reach::Inside => Group(_), Net(_);
    Reach::Picture => Close, Search;
    Reach::Action("switch_device") => Switch(..);
    Reach::Action("show_devices") => ShowDevices;
    Reach::Action("open_page") => ShowCells;
    // The person holds the sensor, or answers whether to delete.
    Reach::Person => Prove(_), Forget;
    Reach::Missing => SwitchGroup(..), Choose(..), End(_), Quiet(..), Change(_), RunHere, AskToForget(_);
});

buttons!(GroupStep {
    Reach::Picture => GoOn, Name, Cancel, Show(_);
    Reach::Person => Remove;
    Reach::Missing => New, Change(_), Pick(_), When(_), Save, AskToRemove(_), Tell(..), Turn(..);
});

buttons!(Step {
    Reach::Inside => Draft(_), Edit(_);
    Reach::Picture => ToNet, Starts(_), Everywhere, Effects(_), Node(_), MoreRooms, Pick(_),
        ShowThing, Back;
    Reach::Action("make_automation") => New;
    Reach::Action("change_automation") => Change;
    Reach::Action("remove_automation") => AskToRemove(_);
    // Kiosk mode takes the chat away, so a person decides it where it says so.
    Reach::Person => Remove, Assign(_);
    Reach::Action("open_page") => Things, Now;
    Reach::Action("change_rooms") => Show(_), Keep, Drop, Screens, AskForKiosk;
    Reach::Missing => Notice, Net(_), NewNet, Devices, Try, Runs(_);
});

buttons!(DraftStep {
    Reach::Picture => Open(_), Dial(_), Done, Search, Cancel;
    Reach::Action("make_automation") => Begins(_), Contact(_), Value(_), Output(_), Group(_),
        On(_), Above(_), Does(_), Turn(..), Day(_), Days(_), Once, Sun(_), Clock, Long(_), You,
        AnyTime, Words;
    // Nothing runs before a person agreed to it here.
    Reach::Person => Save;
});

buttons!(EditStep {
    Reach::Picture => Name, Cancel;
    Reach::Person => Remove;
    Reach::Missing => Everything, Tagged, Nothing, Tag(_), Device(_), Save, AskToRemove(_);
});
