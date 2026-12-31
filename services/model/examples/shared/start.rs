//! The model file with a conversation, as on a real PC.

use std::{path::PathBuf, sync::OnceLock, thread, time::Instant};

use evolos_model::{engine::LanguageModel, session::Session};
use nr_model::format::Model;
use nr_tensor::parallel::POOL;

const TOKENS: usize = 4096;

/// The file format expects the start of a page.
const PAGE: usize = 4096;

pub fn session() -> Session<LanguageModel<'static>> {
    let usual = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/MODEL.GGU");
    let file = std::env::var_os("MODEL").map_or(usual, PathBuf::from);
    let blob = std::fs::read(file).expect("run tools/model.py first");
    let whole = memory(blob.len());
    whole.copy_from_slice(&blob);
    drop(blob);
    let model: &Model = Box::leak(Box::new(
        Model::parse(whole).expect("the model file is damaged"),
    ));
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
    let memory = memory(LanguageModel::memory_needed(model, TOKENS, true));
    let engine =
        LanguageModel::new(model, TOKENS, true, memory, 1, |_| {}).expect("the model does not fit");
    Session::new(engine, || {
        static BEGAN: OnceLock<Instant> = OnceLock::new();
        BEGAN.get_or_init(Instant::now).elapsed()
    })
}

fn memory(bytes: usize) -> &'static mut [u8] {
    let whole = vec![0u8; bytes + PAGE].leak();
    let start = whole.as_ptr().align_offset(PAGE);
    &mut whole[start..start + bytes]
}
