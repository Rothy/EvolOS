//! How the AI gets to what the buttons here do.

use evolos_actions::{Reach, buttons};

use crate::Action;

buttons!(Action {
    Reach::Picture => Close;
    Reach::Action("open_page") => ShowCells;
    Reach::Missing => Set(..);
});
