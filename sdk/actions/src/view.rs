//! What a model can do with the view that is open. It learns of it only while
//! there is one: docs/adr/0039-a-line-in-every-view.md

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use serde::Deserialize;
use serde_json::Value;

use crate::{Action, Kind, Parameter, written};

pub(crate) const CHANGE_VIEW: &str = "change_view";
pub(crate) const USE_VIEW: &str = "use_view";
const MOST_STEPS: usize = 50;

pub const VIEW_ACTIONS: [Action; 2] = [
    Action {
        name: USE_VIEW,
        description: "Does something in the open view for the user, such as filling in fields \
                      and pressing buttons",
        parameters: &[Parameter {
            name: "steps",
            description: "What to do, one after the other",
            kind: Kind::Steps,
            required: true,
        }],
    },
    Action {
        name: CHANGE_VIEW,
        description: "Builds the open view anew with something different, such as another color, \
                      one more button or a new function",
        parameters: &[Parameter {
            name: "how",
            description: "What should be different",
            kind: Kind::Text,
            required: true,
        }],
    },
];

/// The schema of the steps, behind their description.
pub(crate) const STEPS: &str = r#""items": {"type": "object", "properties": {"element": {"type": "string", "description": "The name in quotes, such as Add"}, "value": {"type": "string", "description": "The new value of a field, a number or a choice, and on or off for a switch. Not for buttons"}}, "required": ["element"]}"#;

/// One thing that a person could do in a view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub element: String,
    /// Without one, it is a press.
    pub value: Option<String>,
}

/// What a model has to know before a question at an open view.
pub fn about_view() -> String {
    let tools: Vec<String> = VIEW_ACTIONS.iter().map(Action::describe).collect();
    format!(
        "For the open view you have these functions as well:\n{}\n",
        tools.join("\n")
    )
}

/// What a model wants to do in the open view.
pub fn view_steps(answer: &str) -> Option<Vec<Step>> {
    written(answer)??.steps()
}

/// What a model wants to be different in the open view.
pub fn view_change(answer: &str) -> Option<String> {
    let written = written(answer)??;
    written.argument("how").map(String::from)
}

pub(crate) fn read_steps(value: &Value) -> Option<Vec<Step>> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Written {
        element: String,
        #[serde(default)]
        value: Value,
    }
    let steps: Vec<Written> = match value {
        // Many models learned to write JSON into a text.
        Value::String(text) => serde_json::from_str(text).ok()?,
        value => Vec::deserialize(value).ok()?,
    };
    if steps.is_empty() || steps.len() > MOST_STEPS {
        return None;
    }
    let step = |step: Written| {
        let value = match step.value {
            Value::Null => None,
            Value::String(text) => Some(text),
            Value::Bool(is_on) => Some(if is_on { "on" } else { "off" }.into()),
            Value::Number(number) => Some(number.to_string()),
            Value::Array(_) | Value::Object(_) => return None,
        };
        let element = step.element;
        (!element.trim().is_empty()).then_some(Step { element, value })
    };
    steps.into_iter().map(step).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ACTIONS, Answer, Call, Consent, may_be_call, read};

    fn call(name: &str, arguments: &str) -> String {
        format!(r#"{{"name": "{name}", "arguments": {arguments}}}"#)
    }

    fn step(element: &str, value: Option<&str>) -> Step {
        Step {
            element: element.into(),
            value: value.map(Into::into),
        }
    }

    #[test]
    fn a_model_can_use_the_open_view() {
        let steps = r#"[{"element": "Item", "value": "Milk"}, {"element": "Add"}, {"element": "Done", "value": true}, {"element": "Amount", "value": 2.5}, {"element": "Add", "value": null}]"#;
        let text = serde_json::to_string(steps).unwrap();
        for steps in [steps, &text] {
            let answer = call(USE_VIEW, &format!(r#"{{"steps": {steps}}}"#));
            assert_eq!(read(&answer), Answer::Call(Call::UseView));
            assert!(may_be_call(&answer[..20]));
            assert_eq!(
                view_steps(&answer).unwrap(),
                [
                    step("Item", Some("Milk")),
                    step("Add", None),
                    step("Done", Some("on")),
                    step("Amount", Some("2.5")),
                    step("Add", None),
                ]
            );
        }
        assert_eq!(Call::UseView.consent(), Consent::Never);
    }

    #[test]
    fn steps_are_read_with_care() {
        let many = format!("[{}]", vec![r#"{"element": "Add"}"#; 51].join(","));
        for steps in [
            "[]",
            "null",
            "\"Add\"",
            "[\"Add\"]",
            r#"[{"value": "Milk"}]"#,
            r#"[{"element": " "}]"#,
            r#"[{"element": "Add", "value": ["Milk"]}]"#,
            r#"[{"element": "Add", "program": "x = 1"}]"#,
            &many,
        ] {
            let answer = call(USE_VIEW, &format!(r#"{{"steps": {steps}}}"#));
            assert_eq!(read(&answer), Answer::Unusable, "{answer}");
            assert_eq!(view_steps(&answer), None);
        }
        assert_eq!(read(&call(USE_VIEW, "{}")), Answer::Unusable);
        // Only this one takes more than a text.
        let answer = call("make_tool", r#"{"what": ["a", "b"]}"#);
        assert_eq!(read(&answer), Answer::Unusable);
    }

    #[test]
    fn a_model_can_change_the_open_view() {
        let answer = call(CHANGE_VIEW, r#"{"how": "Blue buttons"}"#);
        assert_eq!(read(&answer), Answer::Call(Call::ChangeView));
        assert_eq!(view_change(&answer).as_deref(), Some("Blue buttons"));
        assert_eq!(read(&call(CHANGE_VIEW, "{}")), Answer::Unusable);
    }

    #[test]
    fn a_model_learns_of_them_only_with_a_view() {
        let text = about_view();
        for action in &VIEW_ACTIONS {
            assert!(ACTIONS.iter().all(|other| other.name != action.name));
            let line = text.lines().find(|line| line.contains(action.name));
            let schema: Value = serde_json::from_str(line.unwrap()).unwrap();
            let schema = &schema["function"]["parameters"]["properties"];
            assert!(schema[action.parameters[0].name]["type"].is_string());
        }
        assert!(text.len() < 1500, "{} bytes", text.len());
    }
}
