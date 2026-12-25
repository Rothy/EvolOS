//! Shows which ready-made view the model chooses for each wish of a file, a
//! JSON list of `{"wish": …}`. Needs the model file:
//!
//! `cargo run --release --example choose -p evolos-model --target x86_64-pc-windows-gnu -- WISHES.json`

use std::time::Instant;

use evolos_catalog::Catalog;
use evolos_protocol::{ModelEvent, ModelRequest, parts};
use evolos_views::{Choice, Offers, Ready};
use serde_json::Value;

#[path = "shared/start.rs"]
mod start;

fn main() {
    let file = std::env::args().nth(1).expect("a file with wishes");
    let wishes = std::fs::read_to_string(file).expect("the wishes");
    let wishes: Vec<Value> = serde_json::from_str(&wishes).expect("a list");
    let catalog = Catalog::built_in();
    let mut session = start::session();
    for (chat, one) in wishes.iter().enumerate() {
        let wish = one["wish"].as_str().expect("a wish");
        let found = catalog.find(wish);
        let ids: Vec<&str> = found.iter().map(|one| &*one.id).collect();
        println!(
            "# {} [{}] {wish}",
            chat + 1,
            one["kind"].as_str().unwrap_or_default()
        );
        println!("  found: {}", ids.join(" "));
        if found.is_empty() {
            println!("  none\n");
            continue;
        }
        let offers = Offers {
            views: found.iter().map(|one| one.offer()).collect(),
            today: "Friday, 25 December 2026, 15:04".into(),
            is_open: false,
        };
        let chat = chat as u32 + 1;
        let began = Instant::now();
        session.request(ModelRequest::NewChat { chat });
        session.request(ModelRequest::View { chat });
        for text in parts(&offers.write()) {
            let text = text.into();
            session.request(ModelRequest::Form { chat, text });
        }
        for text in [wish] {
            let (text, last) = (text.into(), true);
            session.request(ModelRequest::Say { chat, text, last });
        }
        let mut answer = String::new();
        while session.is_busy() {
            session.step();
            for event in session.take_events() {
                if let ModelEvent::Text { text, .. } = event {
                    answer += &text;
                }
            }
        }
        println!("  {answer}  ({:.1} s)\n", began.elapsed().as_secs_f64());
        let choice = Choice::read(&answer).expect("a choice");
        let chosen: Option<&Ready> = choice.view.as_deref().and_then(|id| catalog.get(id));
        if let Some(ready) = chosen {
            evolos_views::check(&ready.filled(&choice)).expect("a valid view");
        }
    }
}
