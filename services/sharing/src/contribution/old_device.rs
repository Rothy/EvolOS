use super::{CONSENT, Contribution, block, fence, titled};
use evolos_protocol::SharingProblem;

const OLD_DEVICE: &str = "<!-- evolos:old-device:1 -->";
const HEAD: &str = "

An AI in EvolOS found this out, and the person who signed in shares it. Nobody has checked it yet.

";
const LONGEST_NAME: usize = 200;

impl Contribution {
    /// Takes the name of the device, an empty line and the notes.
    pub fn of_old_device(text: &str) -> Result<Contribution, SharingProblem> {
        let is_odd = |letter: char| letter.is_control() && letter != '\n';
        let (name, notes) = text.split_once("\n\n").unwrap_or_default();
        let is_name = !name.trim().is_empty() && name.len() <= LONGEST_NAME && !name.contains('\n');
        if !is_name || notes.trim().is_empty() || text.contains(is_odd) {
            return Err(SharingProblem::OldDevice);
        }
        // As a block, no link in it notifies or shows anything.
        let fence = fence([notes].into_iter());
        let notes = block("markdown", notes, &fence);
        Contribution {
            title: titled("Old device", &[name]),
            body: [OLD_DEVICE, HEAD, &notes, CONSENT].concat(),
        }
        .if_short()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::MAX_ISSUE;

    #[test]
    fn everybody_sees_the_notes_and_nothing_acts() {
        let text = "Gateway\n\nChip X1, likely\n```\n@somebody";
        let made = Contribution::of_old_device(text).ok().unwrap();
        assert_eq!(made.title, "Old device: Gateway");
        let block = "\n\n````markdown\nChip X1, likely\n```\n@somebody\n````\n\n";
        assert!(made.body.contains(block) && made.body.ends_with(CONSENT));
        assert!(made.body.starts_with(OLD_DEVICE));
    }

    #[test]
    fn only_notes_with_a_name_are_sent() {
        for text in [
            "",
            "Gateway",
            "Gateway\n\n ",
            "\n\nNotes",
            "A\nB\n\nNotes",
            "A\n\nN\u{7}",
        ] {
            let made = Contribution::of_old_device(text);
            assert_eq!(made.err(), Some(SharingProblem::OldDevice), "{text}");
        }
        let long = std::format!("A\n\n{}", "x".repeat(MAX_ISSUE));
        let made = Contribution::of_old_device(&long);
        assert_eq!(made.err(), Some(SharingProblem::TooLong));
    }
}
