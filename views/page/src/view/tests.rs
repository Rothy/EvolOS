mod scripts;

use std::iter;

use super::*;

const SIMPLE: &str = include_str!("../../pages/simple.html");
const ADDRESS: &str = "https://page.test/";
const SIZE: (u32, u32) = (800, 600);

/// Stands for the program with the window.
struct Window {
    view: View,
    memory: Vec<u32>,
    now: Duration,
}

impl Window {
    fn new() -> Window {
        let mut window = Window {
            view: View::default(),
            memory: vec![0; SIZE.0 as usize * SIZE.1 as usize],
            now: Duration::from_secs(5),
        };
        let engine = window.view.next_message();
        assert_eq!(engine, Some(FromView::Engine(ENGINE.into())));
        window.say(size(SIZE.0, SIZE.1));
        window
    }

    fn with(page: &str) -> Window {
        let mut window = Window::new();
        window.open(ADDRESS, page);
        window
    }

    fn open(&mut self, address: &str, page: &str) {
        self.open_with(address, page, false);
    }

    fn open_with(&mut self, address: &str, page: &str, scripts: bool) {
        let says = self.say(ToView::Open {
            address: address.into(),
            scripts,
        });
        let [(id, _)] = loads(&says)[..] else {
            panic!("{says:?}");
        };
        self.answer(id, page.as_bytes());
    }

    fn answer(&mut self, id: u32, data: &[u8]) {
        for part in data.chunks(MAX_TEXT) {
            let data = part.to_vec();
            self.view.take(ToView::Data { id, data }, self.now);
        }
        self.view.take(ToView::Done { id }, self.now);
    }

    fn say(&mut self, event: ToView) -> Vec<FromView> {
        self.view.take(event, self.now);
        self.says()
    }

    fn says(&mut self) -> Vec<FromView> {
        iter::from_fn(|| self.view.next_message()).collect()
    }

    /// The next picture. The program has shown the last one.
    fn draw(&mut self) -> Vec<FromView> {
        self.view.take(ToView::Shown, self.now);
        self.draw_busy()
    }

    fn draw_busy(&mut self) -> Vec<FromView> {
        self.now += Duration::from_millis(16);
        self.view.draw(&mut self.memory, self.now);
        self.says()
    }

    fn color(&self, x: usize, y: usize) -> u32 {
        self.memory[y * SIZE.0 as usize + x]
    }

    fn key(&mut self, usage: u8) -> Vec<FromView> {
        let says = self.say(key(usage, false));
        self.draw();
        says
    }

    fn click(&mut self, x: i32, y: i32) -> Vec<FromView> {
        let pointer = |pressed| ToView::Pointer { x, y, pressed };
        self.say(pointer(false));
        self.say(pointer(true));
        self.say(pointer(false))
    }
}

fn size(width: u32, height: u32) -> ToView {
    ToView::Size { width, height }
}

fn key(usage: u8, shift: bool) -> ToView {
    ToView::Key {
        key: Key {
            usage,
            shift,
            control: false,
            alt: false,
            alt_graph: false,
            caps_lock: false,
        },
        letter: None,
    }
}

fn letter(letter: char) -> ToView {
    ToView::Key {
        key: Key::default(),
        letter: Some(letter),
    }
}

fn drawn(says: &[FromView]) -> Option<(u32, u32, u32)> {
    says.iter().find_map(|message| match message {
        FromView::Drawn { area, .. } => Some((area.y, area.width, area.height)),
        _ => None,
    })
}

fn loads(says: &[FromView]) -> Vec<(u32, &str)> {
    let load = |message| match message {
        &FromView::Load { id, ref address } => Some((id, address.as_str())),
        _ => None,
    };
    says.iter().filter_map(load).collect()
}

/// The number of the file with this end.
fn load(says: &[FromView], end: &str) -> u32 {
    let loads = loads(says);
    let load = loads.iter().find(|(_, address)| address.ends_with(end));
    load.unwrap_or_else(|| panic!("{end} in {loads:?}")).0
}

fn opened(address: &str) -> Vec<FromView> {
    vec![FromView::Open {
        address: address.into(),
    }]
}

fn is_unused(says: &[FromView]) -> bool {
    matches!(says, [FromView::Unused(_)])
}

#[test]
fn a_page_is_drawn_and_named() {
    let mut window = Window::with(SIMPLE);
    let says = window.draw();
    assert!(says.contains(&FromView::Title("A simple page".into())));
    load(&says, "https://page.test/missing.png");
    assert_eq!(loads(&says).len(), 1);
    assert_eq!(drawn(&says), Some((0, 800, 600)));
    assert_eq!(window.color(0, 0), 0x1B73AC, "the bar at the top");
    assert_eq!(window.color(0, 599), 0x0F1F1E, "the ground");
    assert_eq!(drawn(&window.draw()), None, "nothing is new");
}

#[test]
fn nothing_changes_while_the_program_looks() {
    let mut window = Window::with(SIMPLE);
    window.draw();
    window.say(ToView::Wheel(-1));
    assert!(drawn(&window.draw()).is_some());
    let shown = window.memory.clone();
    window.say(ToView::Wheel(-1));
    assert_eq!(window.draw_busy(), []);
    assert!(window.memory == shown);
    window.say(ToView::Visible(false));
    assert_eq!(window.draw(), [], "nobody sees it");
    window.say(ToView::Visible(true));
    assert!(drawn(&window.draw()).is_some());
}

#[test]
fn styles_come_first_and_a_file_is_asked_for_once() {
    let page = "<link rel=stylesheet href='a.css'><body><img src=b.png><img src='b.png#x'>";
    let mut window = Window::with(page);
    let mut says = window.draw();
    assert_eq!(drawn(&says), None, "it would look wrong without its styles");
    let styles = "@import 'https://page.test/c.css'; body { background: #123456 }";
    window.answer(load(&says, "/a.css"), styles.as_bytes());
    let more = window.draw();
    let id = load(&more, "/c.css");
    says.extend(more);
    window.say(ToView::Failed { id });
    says.extend(window.draw());
    says.extend(window.draw());
    assert_eq!(window.color(5, 300), 0x123456);
    load(&says, "/b.png");
    assert_eq!(loads(&says).len(), 3, "{says:?}");
}

#[test]
fn only_files_over_https_are_asked_for() {
    let page = "<img src='http://page.test/a.png'><img src='file:///etc/passwd'>\
        <img src='ftp://page.test/b.png'><img src='data:image/png;base64,broken'>";
    let mut window = Window::with(page);
    let mut says = window.draw();
    says.extend(window.draw());
    assert_eq!(loads(&says), []);
}

#[test]
fn links_and_forms_are_told() {
    let page = "<style>body { margin: 0 } a, button { display: block; height: 40px }</style>\
        <a href='/next?a=1#b'>Next</a><a href='javascript:x'>No</a>\
        <a href='mailto:a@page.test'>No</a>\
        <form action='/login' method=post><input name=a value=b><button>Send</button></form>";
    let mut window = Window::with(page);
    window.draw();
    assert_eq!(window.click(10, 10), opened("https://page.test/next?a=1#b"));
    let mut sent = Vec::new();
    for y in (45..300).step_by(10) {
        let says = window.click(10, y);
        if !says.is_empty() {
            sent.push(says);
        }
    }
    let send = FromView::Send {
        address: "https://page.test/login".into(),
        kind: "application/x-www-form-urlencoded".into(),
    };
    sent.dedup();
    assert_eq!(sent, [[FromView::Content(b"a=b".to_vec()), send]]);
}

#[test]
fn keys_reach_every_link_and_leave_at_the_end() {
    let page = "<p style='height: 2000px'>Far</p><a href=one>One</a>\
        <a href=hidden style='display: none'>No</a> <a href='http://two.test/'>Two</a>";
    let mut window = Window::with(page);
    window.draw();
    assert_eq!(window.key(keys::TAB), []);
    let blue = window.memory.iter().filter(|color| **color == 0x1B73AC);
    assert!(blue.count() > 50, "the outline can be seen");
    assert_eq!(window.key(keys::ENTER), opened("https://page.test/one"));
    assert_eq!(window.key(keys::TAB), []);
    assert_eq!(window.key(keys::SPACE), opened("http://two.test/"));
    assert!(is_unused(&window.key(keys::TAB)));
    window.say(key(keys::TAB, true));
    assert_eq!(window.key(keys::ENTER), opened("http://two.test/"));
    assert_eq!(window.key(keys::ESCAPE), []);
    assert!(is_unused(&window.key(keys::ESCAPE)));
    assert!(is_unused(&window.key(keys::A)));
}

const SEARCH: &str = "<style>body { margin: 0 } input, button { display: block; height: 40px; \
    width: 300px; box-sizing: border-box; margin: 0 }</style>\
    <form action='/find?old=1'><input name=q><input type=hidden name=l value=de>\
    <button name=go value=1>Find</button></form><p style='height: 2000px'>Far</p>";

#[test]
fn a_person_writes_into_a_field_and_searches() {
    let mut window = Window::with(SEARCH);
    window.draw();
    assert!(is_unused(&window.say(letter('x'))), "no field is chosen");
    window.click(10, 10);
    window.draw();
    let empty = window.memory.clone();
    for next in "Käxse & @1".chars() {
        assert_eq!(window.say(letter(next)), []);
    }
    window.draw();
    assert!(window.memory != empty, "the letters can be seen");
    for _ in 0..7 {
        assert_eq!(window.key(keys::LEFT), []);
    }
    assert_eq!(window.key(keys::BACKSPACE), []);
    let found = "https://page.test/find?q=K%C3%A4se+%26+%401&l=de";
    assert_eq!(window.key(keys::ENTER), opened(found));
    assert_eq!(window.click(10, 50), opened(&format!("{found}&go=1")));
}

#[test]
fn a_search_uses_the_letters_of_its_page() {
    let mut window = Window::new();
    let says = window.say(ToView::Open {
        address: ADDRESS.into(),
        scripts: false,
    });
    let old = SEARCH.replace("Find", "Gl\u{fc}ck");
    let old: Vec<u8> = old.chars().map(|it| it as u8).collect();
    window.answer(load(&says, "/"), &old);
    window.draw();
    window.click(10, 10);
    for next in "Käse€".chars() {
        window.say(letter(next));
    }
    let found = "https://page.test/find?q=K%E4se%26%238364%3B&l=de";
    assert_eq!(window.key(keys::ENTER), opened(found));
}

#[test]
fn a_form_that_is_too_large_says_so_with_one_byte_too_many() {
    let page = format!(
        "<style>* {{ margin: 0 }} button {{ width: 200px; height: 50px }}</style><form method=post>\
         <button>Go</button><input type=hidden name=a value={}></form>",
        "x".repeat(2 * MAX_CONTENT)
    );
    let mut window = Window::with(&page);
    window.draw();
    let says = window.click(10, 10);
    let sizes = says.iter().map(|it| match it {
        FromView::Content(data) => data.len(),
        _ => 0,
    });
    assert_eq!(sizes.sum::<usize>(), MAX_CONTENT + 1);
    assert!(matches!(says.last(), Some(FromView::Send { .. })));
}

#[test]
fn a_field_keeps_only_the_keys_it_needs() {
    let mut window = Window::with(SEARCH);
    window.draw();
    assert_eq!(window.key(keys::TAB), []);
    window.say(letter('a'));
    window.say(letter('b'));
    let with = |usage, control, alt_graph, letter| ToView::Key {
        key: Key {
            usage,
            control,
            alt_graph,
            ..Key::default()
        },
        letter,
    };
    assert!(is_unused(&window.say(with(
        keys::Z,
        true,
        false,
        Some('x')
    ))));
    assert!(is_unused(&window.say(key(keys::F1, false))));
    assert_eq!(window.say(with(keys::A, true, false, Some('a'))), []);
    assert_eq!(window.say(with(keys::A, false, true, Some('€'))), []);
    assert_eq!(window.say(with(keys::A, true, true, Some('@'))), []);
    let found = "https://page.test/find?q=%E2%82%AC%40&l=de";
    assert_eq!(window.key(keys::ENTER), opened(found));
    assert_eq!(window.key(keys::ESCAPE), []);
    assert!(is_unused(&window.say(letter('x'))), "the field was left");
}

#[test]
fn the_ai_does_not_get_what_stands_in_a_field() {
    let mut window = Window::with("<p>Name</p><input type=password name=a>");
    window.draw();
    window.key(keys::TAB);
    for next in "secret".chars() {
        window.say(letter(next));
    }
    let says = window.say(ToView::Read);
    assert_eq!(says, [FromView::Text("Name".into()), FromView::WasRead]);
}

#[test]
fn keys_and_wheel_move_the_page() {
    let page = "<style>body { margin: 0 } div { height: 1000px }</style>\
        <div style='background: #ff0000'></div><div style='background: #00ff00'></div>";
    let mut window = Window::with(page);
    window.draw();
    assert_eq!(window.color(5, 5), 0xFF0000);
    window.key(keys::END);
    assert_eq!(window.color(5, 5), 0x00FF00);
    window.key(keys::HOME);
    assert_eq!(window.color(5, 599), 0xFF0000);
    for down in [keys::PAGE_DOWN, keys::SPACE] {
        window.key(down);
        assert_eq!(window.color(5, 599), 0x00FF00);
        window.key(keys::PAGE_UP);
        assert_eq!(window.color(5, 599), 0xFF0000);
    }
    window.key(keys::PAGE_DOWN);
    window.say(ToView::Wheel(20));
    window.draw();
    assert_eq!(window.color(5, 599), 0xFF0000);
}

#[test]
fn an_address_can_name_a_place_in_the_page() {
    let mut window = Window::new();
    let page = "<style>body { margin: 0 }</style><div style='height: 1000px'></div>\
        <h1 id=here style='margin: 0; height: 900px; background: #00ff00'></h1>";
    window.open("https://page.test/#here", page);
    window.draw();
    assert_eq!(window.color(400, 5), 0x00FF00);
}

#[test]
fn the_next_page_forgets_the_last_one() {
    let mut window = Window::with("<title>One</title><img src=a.png>");
    let picture = load(&window.draw(), "/a.png");
    window.open(ADDRESS, "<title>Two</title>");
    window.answer(picture, b"late");
    assert!(window.draw().contains(&FromView::Title("Two".into())));
}

#[test]
fn a_page_loads_only_the_picture_for_its_window() {
    let page = r#"<img src="old.png" srcset="small.png 400w, large.png 1600w" sizes="100vw">"#;
    for (width, wanted) in [(300, "small.png"), (800, "large.png")] {
        let mut window = Window::new();
        window.view = View::default();
        window.says();
        let says = window.say(ToView::Open {
            address: ADDRESS.into(),
            scripts: false,
        });
        // The page is there before the window has a size.
        window.answer(load(&says, "/"), page.as_bytes());
        assert_eq!(window.draw(), []);
        window.say(size(width, 600));
        let says = [window.draw(), window.draw()].concat();
        let address = format!("{ADDRESS}{wanted}");
        assert_eq!(loads(&says).len(), 1, "{says:?}");
        assert_eq!(loads(&says)[0].1, address);
    }
}

#[test]
fn a_new_size_is_a_whole_picture() {
    let mut window = Window::with(SIMPLE);
    window.draw();
    window.say(size(400, 300));
    assert_eq!(drawn(&window.draw()), Some((0, 400, 300)));
    window.memory.truncate(10);
    window.say(ToView::Wheel(-1));
    assert_eq!(window.draw(), [], "too little memory does no harm");
}

#[test]
fn the_ai_gets_text_and_links() {
    let mut window = Window::with(SIMPLE);
    let says = window.say(ToView::Read);
    let mut text = String::new();
    let mut links = Vec::new();
    for message in &says {
        match message {
            FromView::Text(part) => text += part,
            FromView::Link { text, address } => links.push((text.as_str(), address.as_str())),
            _ => {}
        }
    }
    assert_eq!(says.last(), Some(&FromView::WasRead));
    let words = "It shows bold, slanted and code, umlauts äöüß and a link.\n";
    assert!(text.contains(words), "{text}");
    assert!(!text.contains("border-radius"), "{text}");
    assert!(links.contains(&("First", "https://page.test/first")));
    assert_eq!(Window::new().say(ToView::Read), [FromView::WasRead]);
}

#[test]
fn old_letters_are_read_and_long_texts_are_cut_between_letters() {
    assert_eq!(letters(b"K\xE4se".to_vec()), "Käse");
    assert_eq!(pieces("aäöü", 2).collect::<Vec<_>>(), ["a", "ä", "ö", "ü"]);
    assert_eq!(pieces("", 2).count(), 0);
}

#[test]
fn strange_messages_do_no_harm() {
    let mut window = Window::new();
    let far = ToView::Pointer {
        x: i32::MIN,
        y: i32::MAX,
        pressed: true,
    };
    let events = [
        ToView::Done { id: 7 },
        ToView::Failed { id: 7 },
        ToView::Shown,
        ToView::Wheel(i32::MIN),
        ToView::Leave,
        key(keys::TAB, false),
        far,
        ToView::Started(u64::MAX),
        ToView::Check(3),
        size(0, 9),
        size(1, 1),
    ];
    for address in ["no address", ADDRESS, ""] {
        for event in &events {
            window.say(event.clone());
            window.draw();
        }
        window.open(address, "<p>Text<a href=x>x");
    }
    assert_eq!(window.say(ToView::Check(4)), [FromView::Alive(4)]);
}
