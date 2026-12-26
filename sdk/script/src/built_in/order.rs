//! The order of texts for people, as `localeCompare` knows it.

use core::{cmp::Ordering, iter::Peekable, str::Chars};

use crate::value::Value;

/// Accents and capitals only count if everything else is the same.
pub fn compare(a: &str, b: &str, options: &Value) -> Ordering {
    let option = |name| options.as_object().and_then(|options| options.get(name));
    let by_number = option("numeric").is_some_and(|value| value.truthy());
    let mut order = by_letters(a, b, by_number);
    let sensitivity = option("sensitivity");
    let sensitivity = sensitivity.as_ref().and_then(Value::as_text);
    if sensitivity != Some("base") {
        order = order.then_with(|| by_detail(a, b, |letter| (accent(letter), 0)));
        if sensitivity != Some("accent") {
            order = order.then_with(|| by_detail(a, b, |letter| (0, u32::from(is_large(letter)))));
        }
    }
    order
}

fn by_letters(a: &str, b: &str, by_number: bool) -> Ordering {
    let (mut a, mut b) = (folded(a).peekable(), folded(b).peekable());
    loop {
        let (Some(left), Some(right)) = (a.peek().copied(), b.peek().copied()) else {
            return a.peek().is_some().cmp(&b.peek().is_some());
        };
        if by_number && left.is_ascii_digit() && right.is_ascii_digit() {
            let order = digits(&mut a).total_cmp(&digits(&mut b));
            if order.is_ne() {
                return order;
            }
            continue;
        }
        let order = (class(left), left).cmp(&(class(right), right));
        if order.is_ne() {
            return order;
        }
        a.next();
        b.next();
    }
}

fn digits(letters: &mut Peekable<impl Iterator<Item = char>>) -> f64 {
    let mut number = 0.0;
    while let Some(digit) = letters.peek().and_then(|letter| letter.to_digit(10)) {
        number = number * 10.0 + f64::from(digit);
        letters.next();
    }
    number
}

fn by_detail(a: &str, b: &str, detail: fn(char) -> (u32, u32)) -> Ordering {
    a.chars().map(detail).cmp(b.chars().map(detail))
}

fn is_large(letter: char) -> bool {
    letter.is_uppercase()
}

fn accent(letter: char) -> u32 {
    let small = lower(letter);
    match plain(small) {
        "" => 0,
        _ => small as u32,
    }
}

/// White space, then signs, digits and letters.
fn class(letter: char) -> u8 {
    match letter {
        letter if letter.is_whitespace() => 0,
        letter if letter.is_numeric() => 2,
        letter if letter.is_alphabetic() => 3,
        _ => 1,
    }
}

fn lower(letter: char) -> char {
    letter.to_lowercase().next().unwrap_or(letter)
}

fn folded(text: &str) -> impl Iterator<Item = char> {
    let mut rest = text.chars();
    let mut more: Chars = "".chars();
    core::iter::from_fn(move || {
        if let Some(letter) = more.next() {
            return Some(letter);
        }
        let letter = lower(rest.next()?);
        more = plain(letter).chars();
        Some(more.next().unwrap_or(letter))
    })
}

/// A letter without its accent. Empty if it has none.
fn plain(letter: char) -> &'static str {
    match letter {
        'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ß' => "ss",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => "",
    }
}
