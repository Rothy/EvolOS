//! Shows which view the model makes of a wish. Needs the model file:
//!
//! `cargo run --release --example view -p evolos-model --target x86_64-pc-windows-gnu -- WISH...`
//!
//! A wish that begins with + changes the view before it.

use std::time::Instant;

use evolos_protocol::{ModelEvent, ModelRequest, parts};
use evolos_views::{about_open_view, check, tidy};

#[path = "shared/start.rs"]
mod start;

fn main() {
    let mut session = start::session();
    let mut description = String::new();
    for (chat, wish) in std::env::args().skip(1).enumerate() {
        let chat = chat as u32 + 1;
        let began = Instant::now();
        session.request(ModelRequest::NewChat { chat });
        session.request(ModelRequest::View { chat });
        let mut text = wish.as_str();
        if let Some(change) = wish.strip_prefix('+') {
            text = change.trim();
            for part in parts(&about_open_view(&description)) {
                let text = part.into();
                session.request(ModelRequest::Facts { chat, text });
            }
        }
        session.request(ModelRequest::Say {
            chat,
            text: text.into(),
            last: true,
        });
        description.clear();
        println!("# {wish}");
        while session.is_busy() {
            session.step();
            for event in session.take_events() {
                match event {
                    ModelEvent::Text { text, .. } => description += &text,
                    ModelEvent::Reading { done: 0, total, .. } => {
                        println!("{total} tokens to read")
                    }
                    ModelEvent::Done { end, speed, .. } => println!(
                        "{end:?}, {} tokens written in {:.1} s, {:.1} s altogether",
                        speed.tokens,
                        f64::from(speed.milliseconds) / 1000.0,
                        began.elapsed().as_secs_f64()
                    ),
                    _ => {}
                }
            }
        }
        if let Some(tidied) = tidy(&description) {
            println!(
                "{description}

tidied"
            );
            description = tidied;
        }
        println!("{description}");
        match check(&description) {
            Ok(_) => println!("valid\n"),
            Err(refused) => println!("REFUSED: {}\n", refused.model),
        }
    }
}
