//! What of a view is given away.

use alloc::string::String;

use crate::{
    check,
    check::{read, view},
    json::Json,
};

/// With what the catalog adds, it still has to fit into an entry.
const LONGEST: usize = 30 << 10;

/// A view that is ready for everybody.
pub struct Shareable {
    /// Every letter that others will see. None of them is invisible.
    pub text: String,
    /// It may contain an e-mail address or a phone number.
    pub looks_personal: bool,
}

/// `None` if EvolOS cannot show the view, or if it is too long for others.
pub fn shareable(text: &str) -> Option<Shareable> {
    let mut json = read(text).ok()?;
    view(&json).ok()?;
    // Here the model thinks, and it may repeat what the person wrote.
    if let Json::Object(parts) = &mut json {
        parts.retain(|(name, _)| name != "plan");
    }
    show_all(&mut json);
    let long = serde_json::to_string_pretty(&json).ok()?;
    let text = if long.len() <= LONGEST && check(&long).is_ok() {
        long
    } else {
        serde_json::to_string(&json).ok()?
    };
    if text.len() > LONGEST || check(&text).is_err() {
        return None;
    }
    Some(Shareable {
        text,
        looks_personal: any_text(&json, &looks_personal),
    })
}

/// Nobody can agree to letters that nobody sees.
fn show_all(json: &mut Json) {
    match json {
        Json::Text(text) => *text = visible(text),
        Json::Array(all) => all.iter_mut().for_each(show_all),
        Json::Object(all) => {
            for (name, one) in all {
                *name = visible(name);
                show_all(one);
            }
        }
        _ => {}
    }
}

/// Without the letters that nobody sees.
pub fn visible(text: &str) -> String {
    let letters = text.chars().filter_map(|letter| match letter {
        // Some programs break lines here.
        '\u{85}' | '\u{2028}' | '\u{2029}' => Some(' '),
        '\u{7f}'..='\u{9f}'
        | '\u{ad}'
        | '\u{34f}'
        | '\u{61c}'
        | '\u{115f}'
        | '\u{1160}'
        | '\u{17b4}'
        | '\u{17b5}'
        | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}'
        | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}'
        | '\u{ffa0}'
        | '\u{fff0}'..='\u{fffb}'
        | '\u{e0000}'..='\u{e0fff}' => None,
        _ => Some(letter),
    });
    letters.collect()
}

fn any_text(json: &Json, is_it: &dyn Fn(&str) -> bool) -> bool {
    match json {
        Json::Text(text) => is_it(text),
        Json::Array(all) => all.iter().any(|one| any_text(one, is_it)),
        Json::Object(all) => all
            .iter()
            .any(|(name, one)| is_it(name) || any_text(one, is_it)),
        _ => false,
    }
}

/// Whether it may contain an e-mail address or a phone number.
pub fn looks_personal(text: &str) -> bool {
    let is_address = |word: &str| {
        let mut parts = word.split(['@', '\u{ff20}']);
        let mut name = parts.next().unwrap_or_default();
        parts.any(|place| {
            let is_address = !name.is_empty() && place.starts_with(char::is_alphanumeric);
            name = place;
            is_address
        })
    };
    text.split_whitespace().any(is_address) || has_phone_number(text)
}

fn has_phone_number(text: &str) -> bool {
    const LEAST: usize = 7;
    let is_dash = |letter| matches!(letter, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}');
    let is_between =
        |letter: char| "/().".contains(letter) || is_dash(letter) || letter.is_whitespace();
    let mut digits = 0;
    text.chars().any(|letter| {
        if letter.is_numeric() {
            digits += 1;
        } else if !is_between(letter) {
            digits = 0;
        }
        digits >= LEAST
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    fn with(text: &str) -> Shareable {
        let view = format!(r#"{{"title":"Thing","content":[{{"text":"{text}"}}]}}"#);
        shareable(&view).expect("a view")
    }

    #[test]
    fn only_the_view_is_given_away() {
        let text = r#"Sure! {"title":"Thing","plan":"Anna wants it","values":{"a":1},"content":[{"text":"= {a}"}]} Have fun, Anna."#;
        let shared = shareable(text).expect("a view");
        assert!(!shared.text.contains("Anna") && !shared.text.contains("plan"));
        assert!(shared.text.starts_with("{\n") && shared.text.ends_with('}'));
        assert_eq!(check(&shared.text).unwrap().title, "Thing");
        let again = shareable(&shared.text).expect("a view");
        assert_eq!(again.text, shared.text, "what was shown is what is sent");
        for wrong in ["", "Hi", "{}", r#"{"title":"Thing"}"#, "{\"title\":"] {
            assert!(shareable(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn a_large_view_fits_too() {
        let long = format!(r#"{{"text":"{}"}},"#, "x".repeat(1990)).repeat(14);
        let short = r#"{"text":"x"},"#.repeat(150);
        let text = format!(r#"{{"title":"T","content":[{long}{short}{{"text":"x"}}]}}"#);
        assert!(check(&text).is_ok());
        let shared = shareable(&text).expect("a view");
        assert_eq!(shared.text, text, "without lines, it fits");
    }

    #[test]
    fn what_is_too_long_for_the_catalog_stays_here() {
        let with = |size: usize| {
            let text = "x".repeat(1900);
            let mut view = format!(r#"{{"title":"T","content":[{{"text":"{text}"}}"#);
            while view.len() + 1920 < size {
                view += &format!(r#",{{"text":"{text}"}}"#);
            }
            let rest = size - view.len() - r#",{"text":""}]}"#.len();
            view + &format!(r#",{{"text":"{}"}}]}}"#, "x".repeat(rest))
        };
        let longest = with(LONGEST);
        assert_eq!(longest.len(), LONGEST);
        assert_eq!(shareable(&longest).expect("a view").text, longest);
        let longer = with(LONGEST + 1);
        assert!(check(&longer).is_ok() && shareable(&longer).is_none());
    }

    #[test]
    fn nothing_invisible_is_given_away() {
        let hidden = "a\u{200b}b\u{202e}c\u{e0041}d\u{feff}e\u{7f}f\u{2028}g\u{85}h";
        let shared = with(hidden);
        assert!(shared.text.contains(r#""abcdef g h""#), "{}", shared.text);
        let names = "{\"title\":\"T\",\"values\":{\"a\u{200d}\":1},\"content\":[{\"text\":\"x\"}]}";
        assert!(shareable(names).is_none_or(|shared| !shared.text.contains('\u{200d}')));
        let usual = "Größe: 5 × 羊, “ok” – ½ €";
        let text = with(usual).text;
        assert!(text.contains(usual), "{text}");
    }

    #[test]
    fn what_looks_personal_is_noticed() {
        for text in [
            "Write to anna@example.com today",
            "Call 0171 2345678",
            "+49 (0) 30 / 123-456",
            "030.1234567",
            "anna_@example.com",
            "@anna@example.com",
            "anna\u{200b}@\u{200b}example.com",
            "030\u{2013}123\u{2011}4567",
            "030 12\u{200b}34\u{2009}567",
        ] {
            assert!(with(text).looks_personal, "{text}");
        }
        for text in [
            "2 + 2 = 4",
            "Room 1204",
            "a @ b",
            "100000 steps, 20 days",
            "@",
            "@anna",
        ] {
            assert!(!with(text).looks_personal, "{text}");
        }
        let numbers = r#"{"title":"T","values":{"a":123456789},"content":[{"text":"= {a}"}]}"#;
        assert!(
            !shareable(numbers).unwrap().looks_personal,
            "a number is no text"
        );
    }
}
