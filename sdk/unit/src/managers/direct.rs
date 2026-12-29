//! Calls from one EvolOS of the unit to another one, with one question and its
//! answer. What they say is in [`crate::direct`].

use super::*;
use crate::direct::{Answer, Call, NoPlace};

/// The number of a call, and what has to happen for it.
pub type Called<T> = (u32, Vec<Act<T>>);

impl<P: Part> Managers<P> {
    /// Calls this manager of the unit directly, also if neither of both is the
    /// active one. The number comes back with each [`Act::Answered`], and one of
    /// them is the last one, whatever happens. If four calls are on their way
    /// already, it says [`RemoteRefusal::NotNow`] at once.
    ///
    /// [`RemoteRefusal::NotNow`]: evolos_protocol::RemoteRefusal::NotNow
    pub fn call(
        &mut self,
        to: PublicKey,
        call: &Call,
        me: &Identity,
        now: Duration,
    ) -> Result<Called<P::Told>, NoPlace> {
        // Not built yet, so nobody has a place.
        let _ = (to, call, me, now);
        Err(NoPlace)
    }

    /// Answers the [`Act::Asked`] with this number. After the last answer, the call
    /// is over as soon as the other side has it, see [`Answer::is_last`]. A number
    /// that nobody waits for does nothing.
    pub fn answer(&mut self, id: u32, answer: &Answer, now: Duration) -> Vec<Act<P::Told>> {
        // Not built yet, so nobody has asked.
        let _ = (id, answer, now);
        self.acts()
    }
}
