//! How the AI gets to what the buttons here do.

use evolos_actions::{Reach, SettingId, buttons};

use crate::Action;

buttons!(Action {
    Reach::Picture => Close, Search;
    Reach::Setting(SettingId::Volume) => Volume;
    Reach::Missing => Open(_), Toggle, Position, ShowCells;
});
