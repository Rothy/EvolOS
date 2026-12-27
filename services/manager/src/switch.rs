//! Decides which model runs next.

use alloc::string::String;
use evolos_protocol::{RunningModel, StartProblem, is_offer_id};

/// The storage asks for another model. Its id is empty for the one that came
/// with EvolOS.
pub fn wanted(running: &RunningModel, id: String) -> Option<RunningModel> {
    let is_valid = id.is_empty() || is_offer_id(&id);
    (is_valid && running.id.as_ref() != Some(&id)).then_some(RunningModel {
        id: Some(id),
        problem: None,
        has_included: running.has_included,
    })
}

/// The model did not start. Only one of the user gives way, and only to the
/// one that came with EvolOS, so this ends after one step.
pub fn instead(running: &RunningModel, problem: StartProblem) -> Option<RunningModel> {
    let failed = running.id.clone().filter(|id| !id.is_empty())?;
    running.has_included.then(|| RunningModel {
        id: Some(String::new()),
        problem: Some((failed, problem)),
        has_included: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn runs(id: &str) -> RunningModel {
        RunningModel {
            id: Some(id.into()),
            problem: None,
            has_included: true,
        }
    }

    #[test]
    fn another_model_takes_over() {
        assert_eq!(wanted(&runs(""), "large".into()), Some(runs("large")));
        assert_eq!(wanted(&runs("large"), "".into()), Some(runs("")));
        assert_eq!(
            wanted(&RunningModel::default(), "large".into()),
            Some(RunningModel {
                has_included: false,
                ..runs("large")
            })
        );
        let failed = instead(&runs("large"), StartProblem::Memory).unwrap();
        assert_eq!(wanted(&failed, "large".into()), Some(runs("large")));
    }

    #[test]
    fn the_same_or_a_strange_one_changes_nothing() {
        assert_eq!(wanted(&runs(""), "".into()), None);
        assert_eq!(wanted(&runs("large"), "large".into()), None);
        for id in ["../large", "Large", " "] {
            assert_eq!(wanted(&runs(""), id.into()), None);
        }
    }

    #[test]
    fn a_model_that_fails_gives_way_once() {
        let problem = StartProblem::Unreadable;
        let next = instead(&runs("large"), problem).unwrap();
        assert_eq!(
            next,
            RunningModel {
                problem: Some(("large".into(), problem)),
                ..runs("")
            }
        );
        assert_eq!(instead(&next, problem), None);
        let alone = RunningModel {
            has_included: false,
            ..runs("large")
        };
        assert_eq!(instead(&alone, problem), None);
        assert_eq!(instead(&RunningModel::default(), problem), None);
    }
}
