//! Shows the camera of this computer. A model learns of it only once there is
//! one: docs/adr/0063-cameras.md

use alloc::{format, string::String};

use crate::{Action, words};

pub(crate) const SHOW_CAMERA: &str = "show_camera";

pub const CAMERA_ACTIONS: [Action; 1] = [Action {
    name: SHOW_CAMERA,
    description: "Shows the user the live picture of the camera. You do not see it yourself",
    parameters: &[],
}];

/// What a model has to know before a question while a camera is connected.
pub fn about_camera() -> String {
    format!(
        "A camera is connected. For it you have this function as well:\n{}\n",
        CAMERA_ACTIONS[0].describe()
    )
}

const NAMES: [&str; 4] = ["camera", "webcam", "kamera", "cam"];

/// Whether somebody writes about a camera.
pub fn names_camera(text: &str) -> bool {
    let words = words(text);
    words.iter().any(|word| NAMES.contains(&word.as_str()))
}

/// Whether the text says nothing but to show the camera, or to close it.
/// Everything else is for a model.
pub fn wanted_camera(text: &str) -> Option<bool> {
    const EXTRA: [&str; 19] = [
        "please", "the", "my", "me", "a", "picture", "of", "live", "view", "usb", "now", "bitte",
        "die", "der", "das", "bild", "mir", "meine", "meiner",
    ];
    const ON: [&str; 11] = [
        "open",
        "show",
        "start",
        "turn on",
        "switch on",
        "öffne",
        "zeig",
        "zeige",
        "starte",
        "schalte an",
        "schalte ein",
    ];
    const OFF: [&str; 7] = [
        "close",
        "stop",
        "turn off",
        "switch off",
        "schließe",
        "stoppe",
        "schalte aus",
    ];
    let mut words = words(text);
    let is_name = |word: &String| NAMES.contains(&word.as_str());
    let place = words.iter().position(is_name)?;
    words.remove(place);
    words.retain(|word| !EXTRA.contains(&word.as_str()));
    let order = words.join(" ");
    let is_on = ON.contains(&order.as_str());
    (is_on || OFF.contains(&order.as_str())).then_some(is_on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ACTIONS, Answer, Call, Consent, may_be_call, read};

    #[test]
    fn a_model_can_ask_for_the_camera() {
        let answer = r#"{"name": "show_camera", "arguments": {}}"#;
        assert_eq!(read(answer), Answer::Call(Call::ShowCamera));
        assert!(may_be_call(&answer[..15]));
        assert_eq!(Call::ShowCamera.name(), SHOW_CAMERA);
        assert_eq!(Call::ShowCamera.consent(), Consent::ForOthers);
        assert!(ACTIONS.iter().all(|action| action.name != SHOW_CAMERA));
        let text = about_camera();
        assert!(text.contains("\"show_camera\"") && text.len() < 400);
    }

    #[test]
    fn a_short_order_needs_no_model() {
        for (text, wanted) in [
            ("Open the camera", Some(true)),
            ("show me my webcam, please!", Some(true)),
            ("Show the picture of my camera", Some(true)),
            ("Turn the camera on", Some(true)),
            ("Öffne bitte die Kamera", Some(true)),
            ("Zeig mir das Bild der Webcam", Some(true)),
            ("close the camera.", Some(false)),
            ("turn off my webcam", Some(false)),
            ("Schalte die Kamera aus", Some(false)),
            ("camera", None),
            ("open the door", None),
            ("do not open the camera", None),
            ("open the camera in the garden", None),
            ("open the camera and the light", None),
            ("open camera and camera", None),
            ("Which camera should I buy?", None),
            ("", None),
        ] {
            assert_eq!(wanted_camera(text), wanted, "{text}");
        }
    }

    #[test]
    fn a_question_can_name_the_camera() {
        for text in ["What do you see in my WEBCAM?", "Ist die Kamera an?"] {
            assert!(names_camera(text), "{text}");
        }
        assert!(!names_camera("Tell me about cameramen"));
    }
}
