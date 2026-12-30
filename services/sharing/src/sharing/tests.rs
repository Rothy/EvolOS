use super::*;
use alloc::{string::ToString, vec};
use evolos_protocol::{Bus, TriedDevice};
use serde_json::{Value, json};

const CLIENT: &str = "Iv23 test";
const VIEW: &str = r#"{"title": "Dice", "content": [{"text": "Roll ```\n``` them"}]}"#;
const OFFLINE: SharingProblem = SharingProblem::Connection(FetchProblem::Offline);

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

pub fn driver() -> SharedDriver {
    SharedDriver {
        device: TriedDevice {
            bus: Bus::Usb,
            vendor: 0x04b8,
            product: 0x0202,
            name: "Receipt Printer".into(),
            works: true,
            evolos: "0.8.0".into(),
        },
        documents: "sys/dev/usb/a.c".into(),
        description: "Byte 0 says whether there is paper.".into(),
        guesses: "0x20".into(),
        program: include_str!("../../../workshop/src/example.js").into(),
    }
}

/// The chat and the fetcher around it.
struct World {
    sharing: Sharing,
    now: u64,
    /// What the chat was told and nobody looked at yet.
    told: Vec<SharingEvent>,
    posts: Vec<(u32, PostPlace, String, String)>,
    stops: usize,
}

impl World {
    fn new() -> World {
        let mut world = World {
            sharing: Sharing::new(CLIENT),
            now: 100,
            told: vec![],
            posts: vec![],
            stops: 0,
        };
        world.input(Input::ChatConnected);
        world.input(Input::FetcherConnected);
        assert_eq!(world.told(), [SharingEvent::State(SignIn::Out)]);
        world
    }

    fn input(&mut self, input: Input) {
        let outputs = self.sharing.handle(input, seconds(self.now));
        let mut left = 0;
        for output in outputs {
            match output {
                Output::Chat(event) => self.told.push(event),
                Output::Fetcher(PostRequest::Post {
                    id,
                    place,
                    key,
                    size,
                }) => {
                    self.posts.push((id, place, key, String::new()));
                    left = size as usize;
                    assert!(left <= MAX_POST);
                }
                Output::Fetcher(PostRequest::Data { id, data }) => {
                    let post = self.posts.last_mut().unwrap();
                    assert!(post.0 == id && data.len() <= MAX_TEXT);
                    left -= data.len();
                    post.3 += core::str::from_utf8(&data).unwrap();
                }
                Output::Fetcher(PostRequest::Stop) => self.stops += 1,
            }
        }
        assert_eq!(left, 0, "everything that was promised is sent");
    }

    fn told(&mut self) -> Vec<SharingEvent> {
        core::mem::take(&mut self.told)
    }

    fn share(&mut self, id: u32, text: &str) {
        let parts: Vec<&str> = evolos_protocol::parts(text).collect();
        for (index, part) in parts.iter().enumerate() {
            self.input(Input::Chat(SharingRequest::View {
                id,
                text: (*part).into(),
                last: index + 1 == parts.len(),
            }));
        }
    }

    fn share_driver(&mut self, id: u32, driver: &SharedDriver) {
        for request in driver.requests(id) {
            self.input(Input::Chat(request));
        }
    }

    /// The last thing that was sent, exactly one since the last time.
    fn post(&mut self) -> (PostPlace, String, String) {
        assert_eq!(self.posts.len(), 1, "{:?}", self.posts);
        let (_, place, key, data) = self.posts[0].clone();
        (place, key, data)
    }

    fn answer(&mut self, status: u16, answer: Value) {
        self.answer_text(status, &answer.to_string());
    }

    fn answer_text(&mut self, status: u16, answer: &str) {
        self.post();
        let id = self.posts.remove(0).0;
        self.input(Input::Fetcher(PostEvent::Answer { id, status }));
        for part in answer.as_bytes().chunks(7) {
            let data = part.into();
            self.input(Input::Fetcher(PostEvent::Data { id, data }));
        }
        self.input(Input::Fetcher(PostEvent::Done { id }));
    }

    fn fail(&mut self, problem: FetchProblem) {
        self.post();
        let id = self.posts.remove(0).0;
        self.input(Input::Fetcher(PostEvent::Failed { id, problem }));
    }

    fn pass(&mut self, count: u64) {
        self.now += count;
        self.input(Input::Nothing);
    }

    fn give_code(&mut self) {
        self.answer(200, code());
    }

    fn sign_in(&mut self) {
        self.share(1, VIEW);
        self.give_code();
        self.pass(5);
        self.answer(200, json!({"access_token": "ghu_1", "expires_in": 28800}));
        self.answer(201, issue(7));
        self.told();
    }
}

fn code() -> Value {
    json!({
        "device_code": "3584d83+",
        "user_code": "WDJB-MJHT",
        "verification_uri": "https://github.com/login/device",
        "expires_in": 900,
        "interval": 5,
    })
}

fn issue(number: u32) -> Value {
    json!({"number": number, "user": {"login": "octocat", "id": 1}, "body": "x".repeat(3000)})
}

fn error(name: &str) -> Value {
    json!({"error": name, "error_description": "..."})
}

fn state(state: SignIn) -> SharingEvent {
    SharingEvent::State(state)
}

fn failed(id: u32, problem: SharingProblem) -> SharingEvent {
    SharingEvent::Failed { id, problem }
}

fn shared(id: u32, number: u32) -> SharingEvent {
    let by = "octocat".into();
    SharingEvent::Shared { id, number, by }
}

#[test]
fn the_first_view_asks_the_person_to_sign_in() {
    let mut world = World::new();
    world.share(3, VIEW);
    assert_eq!(world.told(), [state(SignIn::Asking)]);
    let (place, key, form) = world.post();
    assert_eq!((place, &*key), (PostPlace::SignInCode, ""));
    assert_eq!(form, "client_id=Iv23%20test");

    world.give_code();
    assert_eq!(world.told(), [state(SignIn::Code("WDJB-MJHT".into()))]);
    world.pass(4);
    assert_eq!(world.posts, [], "GitHub said when to ask");
    assert_eq!(world.sharing.deadline(), Some(seconds(world.now + 1)));
    world.pass(1);
    let (place, key, form) = world.post();
    assert_eq!((place, &*key), (PostPlace::SignInKey, ""));
    assert_eq!(
        form,
        "client_id=Iv23%20test&device_code=3584d83%2B\
         &grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Adevice_code"
    );

    world.answer(200, error("authorization_pending"));
    world.pass(4);
    assert_eq!((world.posts.len(), world.told().len()), (0, 0));
    world.pass(1);
    world.answer(
        200,
        json!({"access_token": "ghu_1", "token_type": "bearer"}),
    );
    assert_eq!(world.told(), [state(SignIn::In)]);
    let (place, key, text) = world.post();
    assert_eq!((place, &*key), (PostPlace::Issues, "ghu_1"));
    let sent: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(sent["title"], "View: Dice");
    let expected = [
        "<!-- evolos:view:1 -->",
        "",
        "Built with EvolOS and shared by the person who signed in.",
        "",
        "```json",
        VIEW,
        "```",
        "",
        "I may pass this on and share it under the GPL 3 or later, as the \
         [Developer Certificate of Origin](https://developercertificate.org) says.",
    ];
    assert_eq!(sent["body"], expected.join("\n"));
    assert_eq!(sent.as_object().unwrap().len(), 2);

    world.answer(201, issue(12));
    assert_eq!(world.told(), [shared(3, 12)]);
    world.share(4, VIEW);
    assert_eq!(world.post().0, PostPlace::Issues, "one sign-in is enough");
    world.answer(201, issue(13));
    assert_eq!(world.told(), [shared(4, 13)]);
}

#[test]
fn views_go_one_after_another() {
    let mut world = World::new();
    world.sign_in();
    for id in 1..=3 {
        world.share(id, VIEW);
    }
    for id in 1..=3 {
        world.answer(201, issue(id * 10));
        assert_eq!(world.told(), [shared(id, id * 10)]);
    }
    assert_eq!(world.posts, []);
}

#[test]
fn only_views_are_sent() {
    let mut world = World::new();
    world.sign_in();
    let long = format!(r#"{{"title": "{}", "content": []}}"#, "x".repeat(32 << 10));
    let around = format!("```\n{VIEW}");
    let after = format!("{VIEW}\n```\nHello");
    let two = format!("{VIEW}\n```\n{VIEW}");
    let line = VIEW.replace("Roll", "\u{2028}```\u{2028}");
    for text in [
        "",
        "{",
        "{}",
        "Hello",
        "[]",
        &long,
        &around,
        &after,
        &two,
        &line,
        r#"{"title": "Dice"}"#,
        r#"{"title": "Dice", "content": [{"unknown": 1}]}"#,
    ] {
        world.share(5, text);
        assert_eq!(world.told(), [failed(5, SharingProblem::View)], "{text}");
    }
    assert_eq!(world.posts, []);
}

#[test]
fn no_line_of_a_view_ends_its_block() {
    let breaks = VIEW.replace(", ", ",\r\n ");
    for view in [VIEW, &breaks] {
        let issue = Contribution::new(view).ok().unwrap().issue();
        let issue: Value = serde_json::from_slice(&issue).unwrap();
        let body = issue["body"].as_str().unwrap();
        let (_, rest) = body.split_once("```json\n").unwrap();
        let end = rest
            .lines()
            .take_while(|line| !line.trim().starts_with("```"));
        let found: Vec<&str> = end.collect();
        assert_eq!(found, view.lines().collect::<Vec<_>>());
    }
    let raw = "{\"title\": \"A\", \"content\": [{\"text\": \"\n```\n\"}]}";
    assert!(Contribution::new(raw).is_err(), "no JSON");
}

#[test]
fn the_title_is_one_short_line() {
    let title = |text: &str| {
        let view = json!({"title": text, "content": [{"text": "x"}]});
        let issue = Contribution::new(&view.to_string()).ok()?.issue();
        let issue: Value = serde_json::from_slice(&issue).unwrap();
        Some(issue["title"].as_str().unwrap().to_string())
    };
    assert_eq!(title(" A \n\tb ").unwrap(), "View: A b");
    if let Some(long) = title(&"ä".repeat(150)) {
        assert!(long.len() <= MOST_TITLE_BYTES && long.ends_with('ä'));
    }
}

const MOST_TITLE_BYTES: usize = 200;

#[test]
fn a_driver_goes_the_same_way() {
    let mut world = World::new();
    world.sign_in();
    world.share_driver(2, &driver());
    world.share(3, VIEW);
    let (place, key, text) = world.post();
    assert_eq!((place, &*key), (PostPlace::Issues, "ghu_1"));
    let issue_of_driver = Contribution::of_driver(&driver()).ok().unwrap().issue();
    assert_eq!(text.as_bytes(), issue_of_driver);
    world.answer(201, issue(20));
    world.answer(201, issue(30));
    assert_eq!(world.told(), [shared(2, 20), shared(3, 30)]);
}

#[test]
fn half_a_driver_is_not_sent() {
    let mut world = World::new();
    world.sign_in();
    let mut undescribed = driver();
    undescribed.description.clear();
    world.share_driver(1, &undescribed);
    assert_eq!(world.told(), [failed(1, SharingProblem::Driver)]);

    let mut long = driver();
    long.program = "x".repeat(200 << 10);
    world.share_driver(2, &long);
    assert_eq!(world.told(), [failed(2, SharingProblem::TooLong)]);

    let text = String::from("function start() {}");
    let part = DriverPart::Program(text.clone());
    let driver_part = |id, last| {
        let part = part.clone();
        Input::Chat(SharingRequest::Driver { id, part, last })
    };
    world.input(driver_part(3, false));
    world.input(driver_part(4, true));
    let problem = SharingProblem::Driver;
    assert_eq!(world.told(), [failed(3, problem), failed(4, problem)]);
    world.input(driver_part(5, false));
    let id = 5;
    let last = true;
    world.input(Input::Chat(SharingRequest::View { id, text, last }));
    assert_eq!(world.told(), [failed(5, problem)]);
    assert_eq!(world.posts, []);
}

#[test]
fn only_a_few_views_wait() {
    let mut world = World::new();
    for id in 0..=MAX_SHARING as u32 {
        world.share(id, VIEW);
    }
    assert_eq!(
        world.told(),
        [
            state(SignIn::Asking),
            failed(MAX_SHARING as u32, SharingProblem::View)
        ]
    );
}

#[test]
fn a_view_that_never_ends_makes_room_for_the_next_one() {
    let mut world = World::new();
    world.sign_in();
    let part = |id, last| {
        let text = "x".repeat(MAX_TEXT);
        Input::Chat(SharingRequest::View { id, text, last })
    };
    for _ in 0..1000 {
        world.input(part(1, false));
    }
    assert_eq!(world.told(), []);
    world.share(2, VIEW);
    assert_eq!(world.told(), [failed(1, SharingProblem::View)]);
    world.answer(201, issue(1));
    assert_eq!(world.told(), [shared(2, 1)]);
}

#[test]
fn github_can_refuse_to_sign_somebody_in() {
    for (status, answer, problem) in [
        (
            200,
            error("device_flow_disabled"),
            SharingProblem::Refused(400),
        ),
        (404, error("Not Found"), SharingProblem::Refused(404)),
        (503, json!([]), SharingProblem::Refused(503)),
        (200, json!({}), BROKEN),
        (200, json!([1, 2]), BROKEN),
    ] {
        let mut world = World::new();
        world.share(1, VIEW);
        world.share(2, VIEW);
        world.answer(status, answer);
        let expected = [
            state(SignIn::Asking),
            state(SignIn::Out),
            failed(1, problem),
            failed(2, problem),
        ];
        assert_eq!(world.told(), expected);
        world.pass(10_000);
        assert_eq!(world.posts, []);
    }
}

#[test]
fn strange_codes_are_not_shown() {
    for (field, value) in [
        ("user_code", json!("Call 0190 now")),
        ("user_code", json!("A".repeat(17))),
        ("user_code", json!("")),
        ("user_code", json!(5)),
        ("device_code", json!("a\r\nb")),
        ("device_code", json!("x".repeat(5000))),
        ("expires_in", json!(-1)),
        ("interval", json!(1e300)),
    ] {
        let mut world = World::new();
        world.share(1, VIEW);
        let mut answer = code();
        answer[field] = value;
        world.answer(200, answer);
        assert_eq!(world.told().last(), Some(&failed(1, BROKEN)), "{field}");
    }
}

#[test]
fn the_person_can_say_no_or_nothing() {
    for (answer, problem) in [
        (error("access_denied"), SharingProblem::Denied),
        (error("expired_token"), SharingProblem::TooLate),
        (error("incorrect_device_code"), SharingProblem::Refused(400)),
    ] {
        for status in [200, 400] {
            let mut world = World::new();
            world.share(1, VIEW);
            world.give_code();
            world.pass(5);
            world.told();
            world.answer(status, answer.clone());
            assert_eq!(world.told(), [state(SignIn::Out), failed(1, problem)]);
            // The next try begins from the start.
            world.share(2, VIEW);
            assert_eq!(world.post().0, PostPlace::SignInCode);
        }
    }
}

#[test]
fn a_code_ends_even_if_github_never_says_so() {
    let mut world = World::new();
    world.share(1, VIEW);
    world.give_code();
    world.told();
    world.pass(5);
    world.pass(894);
    assert_eq!(world.sharing.deadline(), Some(seconds(world.now + 1)));
    assert_eq!((world.told(), world.stops), (vec![], 0));
    world.pass(1);
    assert_eq!(
        world.told(),
        [state(SignIn::Out), failed(1, SharingProblem::TooLate)]
    );
    assert_eq!(world.stops, 1);
}

#[test]
fn github_can_ask_for_more_patience() {
    let mut world = World::new();
    world.share(1, VIEW);
    world.give_code();
    world.pass(5);
    for (answer, wait) in [
        (error("slow_down"), 10),
        (json!({"error": "slow_down", "interval": 20}), 20),
        (json!({"error": "slow_down", "interval": 1}), 20),
        (error("authorization_pending"), 20),
        (json!({"error": "slow_down", "interval": u64::MAX}), 60),
    ] {
        world.answer(200, answer);
        world.pass(wait - 1);
        assert_eq!(world.posts, []);
        world.pass(1);
        assert_eq!(world.post().0, PostPlace::SignInKey);
    }
}

#[test]
fn a_bad_connection_does_not_end_the_sign_in() {
    let mut world = World::new();
    world.share(1, VIEW);
    world.give_code();
    world.told();
    world.pass(5);
    world.fail(FetchProblem::Unreachable);
    world.pass(5);
    world.answer_text(502, "<html>");
    world.pass(5);
    world.input(Input::FetcherLost);
    world.posts.clear();
    world.pass(5);
    assert_eq!(world.posts, []);
    world.input(Input::FetcherConnected);
    world.pass(5);
    assert_eq!(world.told(), []);
    world.answer(200, json!({"access_token": "ghu_1"}));
    world.answer(201, issue(1));
    assert_eq!(world.told(), [state(SignIn::In), shared(1, 1)]);
}

#[test]
fn without_a_connection_nothing_waits() {
    let mut world = World::new();
    world.input(Input::FetcherLost);
    world.share(1, VIEW);
    assert_eq!(world.told(), [failed(1, OFFLINE)]);
    world.input(Input::FetcherConnected);
    world.share(2, VIEW);
    world.fail(FetchProblem::Identity);
    let problem = SharingProblem::Connection(FetchProblem::Identity);
    assert_eq!(
        world.told(),
        [
            state(SignIn::Asking),
            state(SignIn::Out),
            failed(2, problem)
        ]
    );
    world.share(3, VIEW);
    world.input(Input::FetcherLost);
    assert_eq!(world.told().last(), Some(&failed(3, BROKEN)));
}

#[test]
fn a_view_is_never_sent_twice() {
    let offline = FetchProblem::Offline;
    for event in 0..5 {
        let mut world = World::new();
        world.sign_in();
        world.share(9, VIEW);
        match event {
            0 => world.fail(FetchProblem::Broken),
            1 => {
                world.posts.clear();
                world.input(Input::FetcherLost);
                world.input(Input::FetcherConnected);
            }
            2 => world.answer(201, json!({"number": 1})),
            3 => world.answer(502, json!({})),
            _ => world.fail(offline),
        }
        let problem = match event {
            4 => SharingProblem::Connection(offline),
            _ => SharingProblem::Unconfirmed,
        };
        assert_eq!(world.told(), [failed(9, problem)]);
        world.pass(1000);
        assert_eq!(world.posts, []);
        world.share(10, VIEW);
        assert_eq!(world.post().0, PostPlace::Issues, "still signed in");
    }
}

#[test]
fn a_key_that_no_longer_works_ends_the_sign_in() {
    let mut world = World::new();
    world.sign_in();
    for status in [403, 422, 429, 200] {
        world.share(2, VIEW);
        world.answer(status, json!({"message": "no"}));
        let number = if status == 200 { 400 } else { status };
        assert_eq!(world.told(), [failed(2, SharingProblem::Refused(number))]);
    }
    world.share(3, VIEW);
    world.share(4, VIEW);
    world.answer(401, json!({"message": "Bad credentials"}));
    assert_eq!(
        world.told(),
        [
            failed(3, SharingProblem::SignedOut),
            state(SignIn::Out),
            failed(4, SharingProblem::SignedOut),
        ]
    );
    world.share(5, VIEW);
    assert_eq!(world.post().0, PostPlace::SignInCode);
}

#[test]
fn the_key_is_forgotten_in_time() {
    for (expires, lasts) in [
        (json!(600), 600),
        (json!(u64::MAX), 28800),
        (json!(null), 28800),
        (json!(0), 60),
    ] {
        let mut world = World::new();
        world.share(1, VIEW);
        world.give_code();
        world.pass(5);
        world.answer(200, json!({"access_token": "ghu_1", "expires_in": expires}));
        world.answer(201, issue(1));
        world.told();
        world.pass(lasts - 1);
        assert_eq!(world.told(), []);
        assert_eq!(world.sharing.deadline(), Some(seconds(world.now + 1)));
        world.pass(1);
        assert_eq!(world.told(), [state(SignIn::Out)]);
        assert_eq!(world.sharing.deadline(), None);
    }
}

#[test]
fn stopping_forgets_what_was_not_sent() {
    // While GitHub makes a code, and while the person has it.
    for steps in 0..3 {
        let mut world = World::new();
        world.share(1, VIEW);
        if steps > 0 {
            world.give_code();
        }
        if steps > 1 {
            world.pass(5);
        }
        world.told();
        let id = world.posts.first().map(|post| post.0);
        world.input(Input::Chat(SharingRequest::Stop));
        assert_eq!(world.told(), [state(SignIn::Out)]);
        assert_eq!(world.stops, id.iter().count());
        if let Some(id) = id {
            world.input(Input::Fetcher(PostEvent::Answer { id, status: 200 }));
            world.input(Input::Fetcher(PostEvent::Done { id }));
        }
        world.posts.clear();
        world.pass(5000);
        assert_eq!((world.told(), world.posts.len()), (vec![], 0));
    }
    // A view that is on its way cannot be called back.
    let mut world = World::new();
    world.sign_in();
    world.share(1, VIEW);
    world.share(2, VIEW);
    world.input(Input::Chat(SharingRequest::Stop));
    assert_eq!((world.told(), world.stops), (vec![], 0));
    world.answer(201, issue(8));
    assert_eq!(world.told(), [shared(1, 8)]);
    assert_eq!(world.posts, []);
}

#[test]
fn a_new_chat_hears_nothing_about_the_old_one() {
    let mut world = World::new();
    world.sign_in();
    world.share(1, VIEW);
    world.share(2, VIEW);
    world.input(Input::ChatLost);
    world.input(Input::ChatConnected);
    assert_eq!(world.told(), [state(SignIn::In)]);
    world.answer(201, issue(8));
    assert_eq!((world.told(), world.posts.len()), (vec![], 0));
}

#[test]
fn any_message_in_any_order_is_survived() {
    let mut world = World::new();
    let mut random: u32 = 1;
    let texts = [
        code().to_string(),
        json!({"access_token": "k"}).to_string(),
        issue(3).to_string(),
        error("slow_down").to_string(),
        "\u{0}{".into(),
    ];
    for step in 0..50_000u64 {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let pick = (random >> 16) as usize;
        let id = match pick % 7 {
            0 => u32::MAX,
            _ => world.sharing.posts,
        };
        let input = match pick / 7 % 14 {
            0 => Input::ChatConnected,
            1 => Input::ChatLost,
            2 => Input::FetcherConnected,
            3 if pick.is_multiple_of(5) => Input::FetcherLost,
            4 | 5 => Input::Chat(SharingRequest::View {
                id,
                text: VIEW.into(),
                last: !pick.is_multiple_of(5),
            }),
            6 if pick.is_multiple_of(5) => Input::Chat(SharingRequest::Stop),
            6 => {
                let mut parts = driver().requests(id);
                Input::Chat(parts.swap_remove(pick / 98 % parts.len()))
            }
            7 | 8 => Input::Fetcher(PostEvent::Answer {
                id,
                status: [0, 200, 201, 401, u16::MAX][pick % 5],
            }),
            9 | 10 => Input::Fetcher(PostEvent::Data {
                id,
                data: texts[pick % 5].clone().into(),
            }),
            11 | 12 => Input::Fetcher(PostEvent::Done { id }),
            13 => Input::Fetcher(PostEvent::Failed {
                id,
                problem: FetchProblem::Broken,
            }),
            _ => Input::Nothing,
        };
        world.now = if step == 49_000 { u64::MAX } else { world.now };
        world.now = world.now.saturating_add(pick as u64 % 4);
        world.input(input);
        assert!(world.sharing.waiting.len() <= MAX_SHARING);
        world.told();
        world.posts.clear();
    }
}

#[test]
fn an_endless_answer_ends_the_connection() {
    let mut world = World::new();
    world.share(1, VIEW);
    world.told();
    let id = world.posts.remove(0).0;
    for _ in 0..=MAX_POST / MAX_TEXT {
        let data = vec![b' '; MAX_TEXT];
        world.input(Input::Fetcher(PostEvent::Data { id, data }));
    }
    assert_eq!(world.told(), [state(SignIn::Out), failed(1, BROKEN)]);
    assert_eq!(world.stops, 1);
}
