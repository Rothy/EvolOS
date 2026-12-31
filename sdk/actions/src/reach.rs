//! How the AI gets to what a button does. Each view says it for each kind of button, or
//! EvolOS does not build. So nobody adds a button and forgets the AI.

use crate::{JobId, SettingId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The action with this name does the same.
    Action(&'static str),
    Setting(SettingId),
    Job(JobId),
    /// Another list says it for what is inside.
    Inside,
    /// Changes only what the person sees or types, such as a page, a list or the cursor.
    Picture,
    /// Only a person may do it: type a secret, answer a question of the system, compare
    /// digits, say what they saw, or give somebody rights.
    Person,
    /// The AI cannot do it yet.
    Missing,
}

/// The buttons of a view.
pub trait Buttons: 'static {
    /// The names of all kinds, and how the AI gets there.
    const ALL: &'static [(&'static str, Reach)];

    fn reach(&self) -> Reach;
}

/// Says how the AI gets to each kind of button. A kind that is left out is an error.
///
/// ```
/// use evolos_actions::{Buttons, Reach, buttons};
///
/// enum Action {
///     Close,
///     Restart,
///     Open(usize),
/// }
///
/// buttons!(Action {
///     Reach::Picture => Close, Open(_);
///     Reach::Action("restart") => Restart;
/// });
///
/// assert_eq!(Action::Open(3).reach(), Reach::Picture);
/// assert_eq!(Action::ALL.len(), 3);
/// ```
#[macro_export]
macro_rules! buttons {
    ($buttons:ty { $($reach:expr => $($name:ident $(($($inside:tt)*))?),+;)+ }) => {
        impl $crate::Buttons for $buttons {
            const ALL: &'static [(&'static str, $crate::Reach)] =
                &[$($((stringify!($name), $reach)),+),+];

            fn reach(&self) -> $crate::Reach {
                match self {
                    $($(Self::$name $(($($inside)*))? => $reach,)+)+
                }
            }
        }
    };
}
