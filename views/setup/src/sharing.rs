//! What may be given away of what EvolOS builds for the user.

/// What EvolOS consists of, and what it can build or will build one day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    View,
    Element,
    Logic,
    Ability,
    Driver,
}

impl Part {
    pub const ALL: [Part; 5] = [
        Part::View,
        Part::Element,
        Part::Logic,
        Part::Ability,
        Part::Driver,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Part::View => "Views",
            Part::Element => "Elements",
            Part::Logic => "Processes and logic",
            Part::Ability => "Abilities",
            Part::Driver => "Drivers",
        }
    }

    /// Of the setting on the stick.
    pub(crate) const fn setting(self) -> &'static str {
        match self {
            Part::View => "share.view",
            Part::Element => "share.element",
            Part::Logic => "share.logic",
            Part::Ability => "share.ability",
            Part::Driver => "share.driver",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Consent {
    /// What helps everybody is shared, unless the user says otherwise.
    #[default]
    Always,
    Ask,
    Never,
}

impl Consent {
    pub const ALL: [Consent; 3] = [Consent::Always, Consent::Ask, Consent::Never];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Consent::Always => "Always",
            Consent::Ask => "Ask me",
            Consent::Never => "Never",
        }
    }

    pub(crate) const fn value(self) -> &'static str {
        match self {
            Consent::Always => "always",
            Consent::Ask => "ask",
            Consent::Never => "never",
        }
    }
}

/// What the user wants for each part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Consents([Consent; Part::ALL.len()]);

impl Consents {
    pub fn of(&self, part: Part) -> Consent {
        self.0[part as usize]
    }

    pub fn set(&mut self, part: Part, consent: Consent) {
        self.0[part as usize] = consent;
    }

    /// In a few words.
    pub(crate) fn summary(&self) -> &'static str {
        let first = self.0[0];
        if self.0.iter().all(|&consent| consent == first) {
            first.name()
        } else {
            "Depends on the part"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_parts_are_shared_until_somebody_says_otherwise() {
        let mut consents = Consents::default();
        for part in Part::ALL {
            assert_eq!(consents.of(part), Consent::Always);
        }
        assert_eq!(consents.summary(), "Always");
        for (place, part) in Part::ALL.into_iter().enumerate() {
            consents.set(part, Consent::Never);
            assert_eq!(consents.of(part), Consent::Never);
            for later in &Part::ALL[place + 1..] {
                assert_eq!(consents.of(*later), Consent::Always, "only one changes");
            }
        }
        assert_eq!(consents.summary(), "Never");
        consents.set(Part::View, Consent::Ask);
        assert_eq!(consents.summary(), "Depends on the part");
    }
}
