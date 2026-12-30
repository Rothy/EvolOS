use super::*;

const RED: u32 = 0xFF0000;
const GREEN: u32 = 0x00FF00;
const BLUE: u32 = 0x0000FF;
const GROUND: &str = "<style>body { margin: 0; background: #ff0000 } \
    a, button { display: block; height: 40px; width: 200px }</style><body>";
/// Shows that a script has come this far.
const PASS: &str = "document.body.style.background = '#00ff00';";
const AFTER: &str = "document.body.style.background = '#0000ff';";

fn with(script: &str) -> Window {
    let mut window = Window::new();
    window.open_with(ADDRESS, &format!("{GROUND}<script>{script}</script>"), true);
    window
}

/// Draws until nothing is new, and returns all that it said.
fn settle(window: &mut Window) -> Vec<FromView> {
    let mut says = Vec::new();
    for _ in 0..20 {
        says.extend(window.draw());
    }
    says
}

fn ground(window: &Window) -> u32 {
    window.color(700, 500)
}

fn problems(says: &[FromView]) -> usize {
    let problems = says.iter().filter(|it| matches!(it, FromView::Problem(_)));
    problems.count()
}

#[test]
fn scripts_run_only_if_a_person_allowed_them() {
    let page = format!("{GROUND}<script>{PASS}</script>");
    let mut window = Window::with(&page);
    settle(&mut window);
    assert_eq!(ground(&window), RED);
    window.open_with(ADDRESS, &page, true);
    settle(&mut window);
    assert_eq!(ground(&window), GREEN);
    window.open(ADDRESS, &page);
    settle(&mut window);
    assert_eq!(ground(&window), RED);
}

#[test]
fn a_script_knows_the_time() {
    let mut window = Window::new();
    window.say(ToView::Started(1_798_329_600_000));
    let script = "t.textContent = new Date().toISOString().slice(0, 16)";
    let page = format!("<title id=t></title><script>{script}</script>");
    window.open_with(ADDRESS, &page, true);
    let title = FromView::Title("2026-12-27T00:00".into());
    let says = settle(&mut window);
    assert!(says.contains(&title), "{says:?}");
}

#[test]
fn scripts_wait_for_their_files_and_keep_their_order() {
    let page = format!(
        "{GROUND}<script src=a.js></script><script src=gone.js></script>\
         <script>if (window.first) {{ {PASS} }}</script>"
    );
    let mut window = Window::new();
    window.open_with(ADDRESS, &page, true);
    let says = settle(&mut window);
    assert_eq!(ground(&window), RED);
    window.answer(load(&says, "/a.js"), b"window.first = true;");
    settle(&mut window);
    assert_eq!(ground(&window), RED, "one is still on its way");
    let id = load(&says, "/gone.js");
    window.say(ToView::Failed { id });
    let more = settle(&mut window);
    assert_eq!(ground(&window), GREEN);
    assert_eq!((loads(&says).len(), loads(&more).len()), (2, 0));
}

#[test]
fn a_script_can_only_get_files_that_the_program_brings() {
    let mut window = with(&format!(
        "fetch('/data.json').then((it) => it.json()).then((it) => {{ if (it.a === 1) {{ {PASS} }} }});\
         fetch('/send', {{ method: 'POST', body: 'x' }}).catch(() => {{ window.refused = 1; }});\
         fetch('http://page.test/plain').catch(() => {{ window.plain = 1; }});\
         fetch('/gone').catch(() => {{ if (refused && plain) {{ {AFTER} }} }});"
    ));
    let says = settle(&mut window);
    assert_eq!(loads(&says).len(), 2, "{says:?}");
    window.answer(load(&says, "/data.json"), b"{\"a\": 1}");
    settle(&mut window);
    assert_eq!(ground(&window), GREEN);
    let id = load(&says, "/gone");
    window.say(ToView::Failed { id });
    settle(&mut window);
    assert_eq!(ground(&window), BLUE);
}

#[test]
fn a_script_can_ask_for_files_only_so_often() {
    let mut window = with("for (let i = 0; i < 1000; i++) fetch('/f' + i).catch(() => {});");
    let says = settle(&mut window);
    assert_eq!(loads(&says).len(), 200);
}

#[test]
fn a_script_leaves_no_cookies_and_keeps_nothing() {
    let mut window = with(&format!(
        "document.cookie = 'a=b';\
         if (document.cookie === '' && typeof indexedDB === 'undefined') {{ {PASS} }}"
    ));
    settle(&mut window);
    assert_eq!(ground(&window), GREEN);
}

#[test]
fn a_script_takes_a_click() {
    let page = format!(
        "{GROUND}<button id=b>Go</button><a id=a href=next>Next</a><a href=far>Far</a><script>\
         document.getElementById('b').addEventListener('click', () => {{ {PASS} }});\
         document.getElementById('a').addEventListener('click', (it) => {{\
             it.preventDefault(); {AFTER} }});</script>"
    );
    let mut window = Window::new();
    window.open_with(ADDRESS, &page, true);
    settle(&mut window);
    assert_eq!(window.click(10, 10), []);
    settle(&mut window);
    assert_eq!(ground(&window), GREEN);
    assert_eq!(window.click(10, 50), [], "the script has done it");
    settle(&mut window);
    assert_eq!(ground(&window), BLUE);
    assert_eq!(window.click(10, 90), opened("https://page.test/far"));
}

#[test]
fn a_script_alone_opens_no_page() {
    let page = "<a id=a href=next>Next</a><script>\
        setInterval(() => document.getElementById('a').click(), 1);</script>";
    let mut window = Window::new();
    window.open_with(ADDRESS, page, true);
    let mut says = settle(&mut window);
    says.extend(window.say(ToView::Wheel(1)));
    says.extend(window.say(ToView::Pointer {
        x: 300,
        y: 300,
        pressed: false,
    }));
    let is_open = |it: &FromView| matches!(it, FromView::Open { .. });
    assert!(!says.iter().any(is_open), "{says:?}");
}

#[test]
fn timers_run_only_as_often_as_a_page_is_drawn() {
    let script = "let n = 0; setInterval(() => { t.textContent = String(++n); }, 1);";
    let page = format!("<title id=t></title><script>{script}</script>");
    let mut window = Window::new();
    window.open_with(ADDRESS, &page, true);
    settle(&mut window);
    let rest = window.view.rest(window.now);
    assert!(rest.is_some_and(|rest| rest <= MOVING), "{rest:?}");
    window.view.take(ToView::Shown, window.now);
    let says = window.draw_busy();
    let more = window.draw_busy();
    let is_title = |it: &FromView| matches!(it, FromView::Title(_));
    let count = says.iter().chain(&more).filter(|it| is_title(it)).count();
    assert_eq!(count, 1, "two pictures in 32 ms");
    window.say(ToView::Visible(false));
    assert_eq!(window.view.rest(window.now), None, "nobody sees it");
}

#[test]
fn a_script_that_does_too_much_ends_and_the_page_stays() {
    for (name, script) in [
        ("loop", "while (true) {}"),
        (
            "caught loop",
            "try { while (true) {} } catch { } finally { }",
        ),
        ("recursion", "const f = () => f() + 1; f();"),
        (
            "caught recursion",
            "const f = () => { try { f(); } catch { f(); } }; f();",
        ),
        ("built-in recursion", "const f = () => [1].map(f); f();"),
        ("memory", "new ArrayBuffer(2 ** 46);"),
        ("getter", "const o = { get a() { return this.a; } }; o.a;"),
        ("timer", "setTimeout(() => { while (true) {} }, 1);"),
        (
            "promise",
            "Promise.resolve().then(() => { while (true) {} });",
        ),
    ] {
        let mut window = with(&format!("{PASS} setTimeout(() => {{ {script} }}, 1);"));
        let says = settle(&mut window);
        assert_eq!(ground(&window), GREEN, "{name}: the page stays");
        assert_eq!(problems(&says), 1, "{name}");
        assert_eq!(
            window.view.rest(window.now),
            None,
            "{name}: nothing runs again"
        );
        window.say(ToView::Wheel(-1));
        window.key(keys::END);
    }
}

#[test]
fn a_mistake_in_a_script_is_not_a_limit() {
    let mut window = with(&format!(
        "setTimeout(() => {{ {PASS} }}, 5); nothing.here();"
    ));
    let says = settle(&mut window);
    assert_eq!((problems(&says), ground(&window)), (0, GREEN));
}

#[test]
fn a_script_reads_and_sets_cookies_if_the_page_may_have_them() {
    let mut window = Window::new();
    let says = window.say(ToView::Open {
        address: ADDRESS.into(),
        scripts: true,
    });
    for (text, is_last) in [("a=1; ", false), ("b=2", true)] {
        let text = text.into();
        window.say(ToView::Cookies { text, is_last });
    }
    let script = "document.cookie = 'b=3; Path=/'; t.textContent = document.cookie";
    let page = format!("<title id=t></title><script>{script}</script>");
    window.answer(load(&says, "/"), page.as_bytes());
    let says = settle(&mut window);
    assert!(says.contains(&FromView::Cookie("b=3; Path=/".into())));
    assert!(
        says.contains(&FromView::Title("a=1; b=3".into())),
        "{says:?}"
    );
}
