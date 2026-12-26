//! Tells results apart without keeping them.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use evolos_script::Value;

/// Lists that contain each other could go on forever.
const MOST: usize = 200_000;

/// A number that is only the same for the same values. `None` if they cannot
/// be compared this way.
pub fn fingerprint(values: Vec<(String, Value)>) -> Option<u64> {
    let mut texts: BTreeMap<(usize, usize), u64> = BTreeMap::new();
    let mut print = Print(0xCBF2_9CE4_8422_2325);
    let mut waiting: Vec<Value> = values.iter().map(|(_, value)| value.clone()).collect();
    let mut count = 0;
    while let Some(value) = waiting.pop() {
        count += 1;
        if count + waiting.len() > MOST {
            return None;
        }
        match &value {
            Value::Undefined => print.add(1),
            Value::Null => print.add(2),
            Value::Flag(flag) => print.add(3 + u64::from(*flag)),
            Value::Number(number) => {
                print.add(5);
                print.add((number + 0.0).to_bits());
            }
            Value::Text(text) => {
                let text = text.as_str();
                let place = (text.as_ptr().addr(), text.len());
                print.add(6);
                print.add(*texts.entry(place).or_insert_with(|| {
                    let mut print = Print(text.len() as u64);
                    text.bytes().for_each(|byte| print.add(byte.into()));
                    print.0
                }));
            }
            Value::List(list) => {
                let items = list.items();
                print.add(7);
                print.add(items.len() as u64);
                waiting.extend(items);
            }
            Value::Object(object) => {
                let entries = object.entries();
                print.add(8);
                print.add(entries.len() as u64);
                for (name, value) in entries {
                    name.bytes().for_each(|byte| print.add(byte.into()));
                    waiting.push(value);
                }
            }
            Value::Function(_) => return None,
        }
    }
    Some(print.0)
}

struct Print(u64);

impl Print {
    fn add(&mut self, number: u64) {
        self.0 = (self.0 ^ number).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 ^= self.0 >> 29;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_script::json;

    fn print(json: &str) -> Option<u64> {
        let value = json::read(json).unwrap().value();
        fingerprint(Vec::from([("a".into(), value)]))
    }

    #[test]
    fn only_the_same_values_have_the_same_number() {
        let different = [
            "0",
            "1",
            "null",
            "false",
            "true",
            r#""""#,
            r#""0""#,
            r#""1""#,
            "[]",
            "[0]",
            "[[0]]",
            "[0,1]",
            "[1,0]",
            "[[0],1]",
            "[0,[1]]",
            "{}",
            r#"{"a":1}"#,
            r#"{"b":1}"#,
            r#"{"a":[1]}"#,
            r#"{"a":1,"b":2}"#,
            r#"{"a":2,"b":1}"#,
        ];
        for (at, one) in different.iter().enumerate() {
            assert_eq!(print(one), print(one));
            for other in &different[at + 1..] {
                assert_ne!(print(one), print(other), "{one} {other}");
            }
        }
        assert_eq!(print("-0"), print("0"));
    }

    #[test]
    fn endless_values_are_given_up() {
        let mut list = Value::new_list(Vec::new());
        for _ in 0..60 {
            list = Value::new_list(Vec::from([list.clone(), list]));
        }
        assert_eq!(fingerprint(Vec::from([("a".into(), list)])), None);
    }
}
