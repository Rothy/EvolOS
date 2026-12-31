//! Shows what a model needs and how fast it is: `measure MODEL.gguf [THREADS]`

use evolos_model::engine::{BATCH, Engine, LanguageModel, reason};
use nr_model::format::Model;
use nr_tensor::parallel::POOL;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    fs::File,
    io::Read,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
    time::Instant,
};

const TOKENS: usize = 4096;
const PAGE: usize = 4096;
const QUESTIONS: [&str; 6] = [
    "What is the capital of France?",
    "How much is 17 plus 25?",
    "Explain in two sentences why the sky is blue.",
    "Translate into German: The house is small, but the garden is large.",
    "Which operating system is this?",
    "Write a haiku about winter.",
];

/// Counts how much memory the program uses at most.
struct Counted;

static NOW: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: Only passes on.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), Relaxed) + layout.size();
        MOST.fetch_max(now, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, start: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(start, layout) }
    }
}

#[global_allocator]
static HEAP: Counted = Counted;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let path = arguments.next().expect("name a file");
    let threads: usize = arguments.next().map_or(8, |text| text.parse().unwrap());
    let mut file = File::open(path).unwrap();
    let blob = pages(file.metadata().unwrap().len() as usize);
    file.read_exact(blob).unwrap();

    let before = NOW.load(Relaxed);
    MOST.store(before, Relaxed);
    let start = Instant::now();
    let model = Model::parse(blob).unwrap_or_else(|error| panic!("{} ({error:?})", reason(error)));
    let model = Box::leak(Box::new(model));
    println!("{}: read in {:.2?}", model.meta.name_str(), start.elapsed());
    println!("heap: {} KiB", (MOST.load(Relaxed) - before) >> 10);
    for tokens in [1024, 2048, TOKENS] {
        let mib = LanguageModel::memory_needed(model, tokens, true) >> 20;
        println!("{tokens} tokens need {mib} MiB");
    }

    for _ in 1..threads {
        std::thread::spawn(|| POOL.worker_loop());
    }
    while POOL.ready_workers() < threads - 1 {
        std::thread::yield_now();
    }
    POOL.activate(threads - 1);

    let memory = pages(LanguageModel::memory_needed(model, TOKENS, true));
    let start = Instant::now();
    let mut model = LanguageModel::new(model, TOKENS, true, memory, 1, |_| {}).unwrap();
    println!("ready after {:.2?}", start.elapsed());

    for question in QUESTIONS {
        model.reset();
        for part in model.question(question).chunks(BATCH) {
            model.read(part);
        }
        let mut answer = Vec::new();
        while let Some(bytes) = model.write() {
            answer.extend_from_slice(bytes);
            if answer.len() > 600 {
                break;
            }
        }
        println!("\n> {question}\n{}", String::from_utf8_lossy(&answer));
    }

    model.reset();
    let long = model.question(&"All people are born free and equal. ".repeat(60));
    let start = Instant::now();
    long.chunks(BATCH).for_each(|part| model.read(part));
    let reading = long.len() as f32 / start.elapsed().as_secs_f32();
    model.reset();
    let question = model.question("Tell me a long story about the sea.");
    model.read(&question);
    let start = Instant::now();
    let written = (0..100).take_while(|_| model.write().is_some()).count();
    let writing = written as f32 / start.elapsed().as_secs_f32();
    println!("\n{threads} threads: reads {reading:.0} and writes {writing:.1} tokens per second");
}

fn pages(bytes: usize) -> &'static mut [u8] {
    let whole = vec![0; bytes + PAGE].leak();
    let start = whole.as_ptr().align_offset(PAGE);
    &mut whole[start..start + bytes]
}
