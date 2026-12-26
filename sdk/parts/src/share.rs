//! What of a part is given away.

use alloc::string::String;

/// A part that is ready for everybody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shareable {
    /// Every letter that others will see. None of them is invisible.
    pub text: String,
    /// It may contain an e-mail address or a phone number.
    pub looks_personal: bool,
}

pub fn shareable(_text: &str) -> Shareable {
    todo!()
}
