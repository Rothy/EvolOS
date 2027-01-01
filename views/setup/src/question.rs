//! Tells the questions of a view apart, so that an answer never belongs to another
//! one than the person saw.
//! See docs/adr/0073-operate-another-evolos.md

use core::fmt::{Debug, Write};

use crate::{Setup, state::Question};

struct Print(u64);

impl Write for Print {
    fn write_str(&mut self, text: &str) -> core::fmt::Result {
        for byte in text.bytes() {
            self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        }
        Ok(())
    }
}

/// A number that stays the same while the question is about the same.
pub fn key_of(about: &impl Debug) -> u64 {
    let mut print = Print(0xCBF2_9CE4_8422_2325);
    // Only a value that cannot be written ends early, and it does so each time.
    let _ = write!(print, "{about:?}");
    print.0
}

impl Setup {
    /// Which question is open. It is another number as soon as it is about something
    /// else.
    pub fn question_key(&self) -> Option<u64> {
        let question = self.question.as_ref()?;
        Some(match question {
            Question::UseModel(index) => key_of(&(question, self.models.list().get(*index))),
            _ => key_of(question),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::{DeviceIds, DiskContent, DiskInfo, SystemPart};
    use std::{collections::BTreeSet, time::Duration};

    /// A new question has to get a place here, so that the test below knows it.
    fn after(question: Option<&Question>) -> Option<Question> {
        Some(match question {
            None => Question::Load("small".into()),
            Some(Question::Load(_)) => Question::UseModel(0),
            Some(Question::UseModel(_)) => Question::Install(DiskInfo {
                number: 1,
                name: "Disk".into(),
                bytes: 1 << 30,
                content: DiskContent::Empty,
                about: String::new(),
                is_start: false,
                inside: None,
            }),
            Some(Question::Install(_)) => Question::CopyKeys(1),
            Some(Question::CopyKeys(_)) => Question::OpenNetwork("Cafe".into()),
            Some(Question::OpenNetwork(_)) => Question::RemoveDriver(DeviceIds::default()),
            Some(Question::RemoveDriver(_)) => Question::LoadDriver(DeviceIds::default()),
            Some(Question::LoadDriver(_)) => Question::Part(SystemPart::Music, true),
            Some(Question::Part(..)) => return None,
        })
    }

    #[test]
    fn each_question_has_its_own_number() {
        let mut setup = Setup::default();
        assert_eq!(setup.question_key(), None);
        // Each kind once, and some of them about something else, too.
        let mut questions = vec![
            Question::Load("large".into()),
            Question::UseModel(1),
            Question::CopyKeys(2),
            Question::Part(SystemPart::Music, false),
        ];
        let mut last = None;
        while let Some(question) = after(last.as_ref()) {
            questions.push(question.clone());
            last = Some(question);
        }
        let mut keys = BTreeSet::new();
        for question in questions {
            setup.question = Some(question);
            let key = setup.question_key();
            assert!(key.is_some());
            setup.clock.tick(Duration::from_secs(keys.len() as u64));
            assert_eq!(setup.question_key(), key, "time is no other question");
            assert!(keys.insert(key), "{:?}", setup.question);
        }
        setup.question = None;
        assert_eq!(setup.question_key(), None);
    }
}
