//! How the AI gets to what the buttons here do.

use evolos_actions::{JobId, Reach, SettingId, buttons};

use crate::Action;

buttons!(Action {
    Reach::Picture => Close, Search;
    Reach::Setting(SettingId::Volume) => Volume;
    Reach::Action("open_page") => ShowCells;
    Reach::Job(JobId::PauseMusic) => Toggle;
    Reach::Action("choose") => Open(_);
    Reach::Missing => Position;
});
