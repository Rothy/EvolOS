use super::*;
use crate::{
    Form, Ready, Rules, begin_with, check,
    description::{Single, Start, Value},
    tests::Random,
};

const LIST: &str = r#"{
    "about": "Keeps a list",
    "words": ["list"],
    "fill in": {
        "title": "the name of the list",
        "goal": "how many",
        "note": "a remark",
        "kind": "which kind",
        "rows": "what is on it"
    },
    "view": {
        "title": "List",
        "values": {
            "goal": 5, "note": "", "kind": "food", "hidden": 1,
            "rows": [{"name": "", "count": 0, "done": false}]
        },
        "content": [
            {"number": "goal", "label": "Goal", "min": 1, "max": 9},
            {"input": "note", "label": "Note"},
            {"choice": "kind", "label": "Kind", "options": ["food", "tools"]},
            {"text": "{hidden} {title}"},
            {"list": "rows", "content": [{"text": "{item.name} {item.count}"}]}
        ]
    }
}"#;

const TIP: &str = r#"{
    "about": "Splits a bill",
    "words": ["tip"],
    "fill in": {"bill": "the bill", "is_shared": "whether they share it"},
    "view": {
        "title": "Tip",
        "values": {"bill": 50, "is_shared": false},
        "content": [{"text": "{bill}"}, {"switch": "is_shared", "label": "Share"}]
    }
}"#;

fn ready(id: &str, text: &str) -> Ready {
    Ready::read(id, &text.replace("{hidden} {title}", "{hidden}")).unwrap()
}

fn offers() -> Offers {
    Offers {
        views: vec![ready("list", LIST).offer(), ready("tip", TIP).offer()],
        today: "Friday, 25 December 2026".into(),
        is_open: false,
    }
}

const FULL: &str = r#"{"view":"list","values":{"title":"Für Öl","goal":-2.5,"note":"","kind":"tools","rows":[{"name":"Milk","count":2},{"name":"€","count":0}]}}"#;
const TIPPED: &str = r#"{"view":"tip","values":{"bill":80,"is_shared":true}}"#;
const HALF: &str =
    r#"{"view":"list","values":{"title":null,"goal":2,"note":null,"kind":null,"rows":null}}"#;

#[test]
fn a_form_lets_valid_choices_pass() {
    for text in [FULL, HALF, TIPPED, NOTHING] {
        let mut form = Form::new(&offers());
        for (at, byte) in text.bytes().enumerate() {
            assert!(!form.is_complete());
            assert!(form.allows(&[byte]), "{}<<<", &text[..at]);
            assert!(form.add(&[byte]));
        }
        assert!(form.is_complete() && form.close().is_empty());
        assert!(!form.allows(b" "));
        assert!(Form::new(&offers()).add(text.as_bytes()));
        assert!(Choice::read(text).is_some());
    }
}

#[test]
fn a_form_refuses_everything_else() {
    let wrong = [
        (r#"{"view":"#, " "),
        (r#"{"view":""#, "other"),
        (r#"{"view":"tip","values":{"bill":"#, "\"80\""),
        (r#"{"view":"tip","values":{"bill":"#, "nil"),
        (r#"{"view":"tip","values":{"bill":"#, "0123"),
        (r#"{"view":"tip","values":{"bill":"#, "1e9"),
        (r#"{"view":"tip","values":{"bill":"#, "-,"),
        (r#"{"view":"tip","values":{"bill":"#, "1.,"),
        (r#"{"view":"tip","values":{"bill":"#, "1234567890123"),
        (r#"{"view":"tip","values":{"bill":1,"is_shared":"#, "maybe"),
        (r#"{"view":"list","values":{"title":""#, "a\\"),
        (r#"{"view":"list","values":{"title":""#, "{goal}"),
        (r#"{"view":"list","values":{"title":""#, "a\nb"),
    ];
    for (start, rest) in wrong {
        let mut form = Form::new(&offers());
        assert!(form.add(start.as_bytes()), "{start}");
        assert!(!form.add(rest.as_bytes()), "{start}<<<{rest}");
        let mut text = start.as_bytes().to_vec();
        text.extend(form.close());
        assert!(Choice::read(std::str::from_utf8(&text).unwrap()).is_some());
    }
    let mut form = Form::new(&offers());
    assert!(form.add(br#"{"view":"list","values":{"title":""#));
    assert!(form.add("ä".repeat(most::TEXT).as_bytes()));
    assert!(!form.allows(b"x") && form.allows(b"\""));
}

#[test]
fn a_list_ends_at_its_limit() {
    let mut form = Form::new(&offers());
    assert!(
        form.add(
            br#"{"view":"list","values":{"title":"","goal":1,"note":"","kind":"food","rows":["#
        )
    );
    let row = br#"{"name":"","count":1}"#;
    for _ in 1..most::ROWS {
        assert!(form.add(row) && form.add(b","));
    }
    assert!(form.add(row));
    assert!(!form.allows(b",") && form.add(b"]}}"));
    assert!(form.is_complete());
}

/// Whatever a model writes and wherever it ends, a choice comes out that the
/// view accepts.
#[test]
fn every_way_through_a_form_ends_in_a_valid_view() {
    let mut random = Random(7);
    let pieces: [&[u8]; 14] = [
        b"\"", b"]", b"{", b",", b"}", b"1", b"0", b".5", b"-", b"a", b"none\"", b"list\"",
        b"tip\"", b"\xc3",
    ];
    for _ in 0..3000 {
        let mut form = Form::new(&offers());
        let mut text = Vec::new();
        for _ in 0..random.below(400) {
            let piece = if random.below(2) == 0 {
                pieces[random.below(pieces.len())].to_vec()
            } else {
                vec![random.below(256) as u8]
            };
            let is_allowed = form.allows(&piece);
            assert_eq!(form.add(&piece), is_allowed);
            if is_allowed {
                text.extend(piece);
            }
        }
        text.extend(form.close());
        assert!(form.is_complete());
        let text = std::str::from_utf8(&text).unwrap();
        let choice = Choice::read(text).unwrap_or_else(|| panic!("{text}"));
        if let Some(id) = &choice.view {
            let ready = if id == "list" {
                ready("list", LIST)
            } else {
                ready("tip", TIP)
            };
            check(&ready.filled(&choice).description).unwrap();
        }
    }
}

#[test]
fn a_form_without_a_way_out_ends_too() {
    let field = Field {
        name: "x".into(),
        about: String::new(),
        takes: Takes::OneOf {
            now: String::new(),
            all: Vec::new(),
        },
    };
    let mut offers = Offers::default();
    offers.views.push(Offer {
        id: "x".into(),
        about: String::new(),
        words: String::new(),
        fields: vec![field],
    });
    let mut form = Form::new(&offers);
    assert!(form.add(br#"{"view":"x","values":{"x":"#));
    assert_eq!(form.close(), b"null}}");
    assert_eq!(Form::new(&Offers::default()).close(), NOTHING.as_bytes());
}

#[test]
fn a_question_and_its_schema_name_everything() {
    let offers = offers();
    let question = offers.question();
    for part in [
        "\"list\": Keeps a list",
        "  title: the name of the list, a text\n",
        "  goal: how many, a number\n",
        "  kind: which kind, one of \"food\" \"tools\"\n",
        "  rows: what is on it, rows [{\"name\":TEXT,\"count\":NUMBER}]\n",
        "  is_shared: whether they share it, true or false\n",
        "Today is Friday, 25 December 2026.",
    ] {
        assert!(question.contains(part), "{part}\n{question}");
    }
    assert!(!question.contains("hidden") && question.ends_with("The wish: "));
    let now = Offers {
        is_open: true,
        ..offers.clone()
    };
    for part in [
        "a text, now \"List\"",
        "a number, now 5",
        "}], now []",
        "now false",
    ] {
        assert!(now.question().contains(part), "{part}\n{}", now.question());
    }
    let schema: Json = serde_json::from_str(&offers.schema()).unwrap();
    assert!(matches!(schema, Json::Object(_)));
    let sent = serde_json::to_string(&offers).unwrap();
    assert_eq!(serde_json::from_str::<Offers>(&sent).unwrap(), offers);
}

fn filled(values: &str) -> Vec<(String, Json)> {
    let text = format!(r#"{{"view":"list","values":{{{values}}}}}"#);
    let view = ready("list", LIST).filled(&Choice::read(&text).unwrap());
    let view = view.description;
    let Ok(Json::Object(parts)) = serde_json::from_str(&view) else {
        panic!("{view}");
    };
    let title = parts[0].clone();
    let Some((_, Json::Object(mut values))) = parts.into_iter().find(|(name, _)| name == "values")
    else {
        panic!("{view}");
    };
    values.push(title);
    values
}

fn value(values: &str, name: &str) -> String {
    let all = filled(values);
    let (_, value) = all.iter().find(|(one, _)| one == name).unwrap();
    serde_json::to_string(value).unwrap()
}

#[test]
fn only_what_fits_is_filled_in() {
    for (values, name, expected) in [
        (r#""goal":7"#, "goal", "7"),
        (r#""goal":null"#, "goal", "5"),
        (r#""goal":100"#, "goal", "9"),
        (r#""goal":-3"#, "goal", "1"),
        (r#""goal":"7""#, "goal", "5"),
        (r#""hidden":7"#, "hidden", "1"),
        (r#""kind":"tools""#, "kind", "\"tools\""),
        (r#""kind":"cars""#, "kind", "\"food\""),
        (r#""title":" New ""#, "title", "\"New\""),
        (r#""title":"""#, "title", "\"List\""),
        (
            r#""rows":[]"#,
            "rows",
            r#"[{"name":"","count":0,"done":false}]"#,
        ),
        (
            r#""rows":[{"name":"A","count":2},{"name":"","count":0},{"count":3,"done":true}]"#,
            "rows",
            r#"[{"name":"A","count":2,"done":false},{"name":"","count":3,"done":false}]"#,
        ),
    ] {
        assert_eq!(value(values, name), expected, "{values}");
    }
    let long = format!(r#""note":"{}""#, "ä".repeat(most::TEXT * 2));
    assert_eq!(value(&long, "note").chars().count(), most::TEXT + 2);
}

#[test]
fn what_had_to_be_adjusted_is_told() {
    let list = ready("list", LIST);
    for (values, expected) in [
        (r#""goal":7"#, vec![]),
        (r#""goal":null"#, vec![]),
        (r#""goal":100"#, vec!["how many".to_string()]),
    ] {
        let text = format!(r#"{{"view":"list","values":{{{values}}}}}"#);
        let filled = list.filled(&Choice::read(&text).unwrap());
        assert_eq!(filled.adjusted, expected, "{values}");
    }
}

#[test]
fn a_repeated_question_is_no_answer() {
    let values = r#""title":" The name of the list ""#;
    assert_eq!(value(values, "title"), "\"List\"");
}

#[test]
fn a_view_begins_with_other_values() {
    let list = ready("list", LIST).description();
    let set = |values: &mut Vec<Value>, name: &str, start: Start| {
        values
            .iter_mut()
            .find(|one| one.name == name)
            .unwrap()
            .start = start;
    };
    let mut values = check(&list).unwrap().values;
    set(&mut values, "goal", Start::Single(Single::Number(8.0)));
    set(
        &mut values,
        "note",
        Start::Single(Single::Text("\"{x}\"".into())),
    );
    let Start::List(mut rows) = values.last().unwrap().start.clone() else {
        panic!("{values:?}");
    };
    rows.rows = vec![vec![
        Single::Text("Milk".into()),
        Single::Number(2.0),
        Single::Flag(true),
    ]];
    set(&mut values, "rows", Start::List(rows.clone()));
    let begun = |values: &[Value]| check(&begin_with(&list, values)).unwrap().values;
    assert_eq!(begun(&values), values);

    let gone = Value {
        name: "gone".into(),
        start: Start::Single(Single::Number(1.0)),
    };
    assert_eq!(begun(&[gone]), begun(&[]));
    rows.rows = Vec::new();
    set(&mut values, "rows", Start::List(rows));
    set(&mut values, "goal", Start::Single(Single::Number(f64::NAN)));
    let mut expected = values.clone();
    set(&mut expected, "goal", Start::Single(Single::Number(0.0)));
    assert_eq!(begun(&values), expected);
    assert_eq!(begin_with("no view", &values), "no view");
}

#[test]
fn an_open_view_offers_its_present_values() {
    let list = ready("list", LIST);
    let choice = Choice::read(FULL).unwrap();
    let open = list.clone().with(&list.filled(&choice).description);
    let offer = open.offer();
    let Takes::Text { now } = &offer.fields[0].takes else {
        panic!("{offer:?}");
    };
    assert_eq!(now, "Für Öl");
    let Takes::Rows { now, .. } = &offer.fields[4].takes else {
        panic!("{offer:?}");
    };
    assert_eq!(now.len(), 2);
    let same = Choice::read(r#"{"view":"list","values":{}}"#).unwrap();
    assert_eq!(open.filled(&same).description, open.description());
}

#[test]
fn a_choice_is_read_out_of_other_text() {
    let choice = |text| Choice::read(text).map(|choice| choice.view);
    assert_eq!(
        choice("Sure!\n```json\n{\"view\": \"tip\"}\n```"),
        Some(Some("tip".into()))
    );
    assert_eq!(choice(NOTHING), Some(None));
    for text in [
        "",
        "tip",
        "}{",
        "{}",
        r#"{"view":1}"#,
        r#"{"title":"T","content":[]}"#,
    ] {
        assert_eq!(choice(text), None, "{text}");
    }
}

#[test]
fn only_a_choice_among_the_offers_counts() {
    for text in [FULL, TIPPED, NOTHING] {
        offers().check(text).unwrap();
    }
    for text in ["No.", r#"{"view":"other"}"#, r#"{"title":"T"}"#] {
        assert!(offers().check(text).unwrap_err().model.contains("none"));
    }
}

#[test]
fn an_entry_says_why_it_cannot_be_used() {
    let without = |part: &str, other: &str| {
        let text = TIP.replace(part, other);
        assert_ne!(text, TIP);
        Ready::read("tip", &text).unwrap_err()
    };
    assert!(without(r#""words": ["tip"],"#, "").contains("words"));
    assert!(without(r#""bill": "the bill""#, r#""gone": "x""#).contains("fill in"));
    assert!(without(r#""about""#, r#""more""#).contains("the parts are"));
    without("{bill}", "{gone}");
    without("}", "");
    assert!(without("Splits a bill", &"a".repeat(300)).contains("too long"));
    assert!(without(r#""tip""#, &format!(r#""{}""#, "a".repeat(50))).contains("too long"));
    assert!(without(r#""tip""#, &vec![r#""tip""#; 50].join(",")).contains("too long"));
    assert!(without("Splits a bill", &"a".repeat(40 << 10)).contains("too long"));
    Ready::read("tip", "[]").unwrap_err();
}

#[test]
fn a_question_can_be_asked_in_two_steps() {
    let offers = offers();
    let names = offers.to_choose();
    for (view, name) in offers.views.iter().zip(names.views.iter().rev()) {
        assert_eq!(view.id, name.id);
        assert!(name.about.starts_with(&view.about) && name.about.contains(&view.words));
        assert!(name.fields.is_empty());
        let only = offers.only(&view.id).unwrap();
        assert_eq!(only.views, std::slice::from_ref(view));
        assert_eq!(only.today, offers.today);
    }
    assert_eq!(offers.only("gone"), None);
}
