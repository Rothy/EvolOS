//! Shows which view the model makes of a wish. Needs the model file:
//!
//! `cargo run --release --example view -p evolos-model --target x86_64-pc-windows-gnu -- WISH...`
//!
//! A wish that begins with + changes the view before it.

use std::{path::PathBuf, sync::OnceLock, thread, time::Instant};

use evolos_model::{engine::LanguageModel, session::Session};
use evolos_protocol::{ModelEvent, ModelRequest, parts};
use evolos_views::{about_open_view, check, tidy};
use nr_model::format::Model;
use nr_tensor::parallel::POOL;

const TOKENS: usize = 4096;

/// The file format expects the start of a page.
const PAGE: usize = 4096;

fn main() {
    let usual = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/MODEL.GGU");
    let file = std::env::var_os("MODEL").map_or(usual, PathBuf::from);
    let blob = std::fs::read(file).expect("run tools/model.py first");
    let whole = memory(blob.len());
    whole.copy_from_slice(&blob);
    drop(blob);
    let model = Model::parse(whole).expect("the model file is damaged");
    let helpers = thread::available_parallelism()
        .map_or(1, |all| all.get() / 2)
        .min(8)
        - 1;
    for _ in 0..helpers {
        thread::spawn(|| POOL.worker_loop());
    }
    while POOL.ready_workers() < helpers {
        thread::yield_now();
    }
    POOL.activate(helpers);
    let memory = memory(LanguageModel::memory_needed(&model, TOKENS));
    let engine =
        LanguageModel::new(&model, TOKENS, memory, 1, |_| {}).expect("the model does not fit");
    let mut session = Session::new(engine, || {
        static BEGAN: OnceLock<Instant> = OnceLock::new();
        BEGAN.get_or_init(Instant::now).elapsed()
    });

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

fn memory(bytes: usize) -> &'static mut [u8] {
    let whole = vec![0u8; bytes + PAGE].leak();
    let start = whole.as_ptr().align_offset(PAGE);
    &mut whole[start..start + bytes]
}
