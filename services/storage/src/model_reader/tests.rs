use super::*;
use crate::models::tests::{Pc, add, block_of, content, in_one_piece, link, put, volume};
use alloc::vec;
use evolos_protocol::{RunningModel, ToManager};

/// In several pieces, some backwards, and longer than one part.
const CLUSTERS: [&[u32]; 5] = [&[5, 6, 8], &[7], &[3001, 3000], &[3300], &[3301, 3302]];

fn included(name: &[u8; 11], content: &[u8]) -> Pc {
    let long: Vec<u32> = (3010..3210).collect();
    let mut clusters = CLUSTERS.concat();
    clusters.extend(long);
    clusters.truncate(content.len().div_ceil(BLOCK));
    let mut stick = volume(|cluster| clusters.contains(&cluster) || in_one_piece(cluster));
    for (cluster, data) in clusters.iter().zip(content.chunks(BLOCK)) {
        put(&mut stick, block_of(*cluster), 0, data);
    }
    let bytes = content.len() as u32;
    add(&mut stick, 3, 1, name, bytes, &clusters);
    Pc::new(stick)
}

fn run(pc: &mut Pc, id: Option<&str>) {
    pc.storage.running_model(RunningModel {
        id: id.map(Into::into),
        ..RunningModel::default()
    });
    pc.storage.model_connected();
}

fn ask(pc: &mut Pc, request: ModelFileRequest) -> Answer {
    pc.storage.model_file_request(request);
    answer(pc).expect("no answer")
}

fn answer(pc: &mut Pc) -> Option<Answer> {
    for _ in 0..20 {
        let answer = pc.storage.read_model(&mut pc.disks, pc.time);
        if answer.is_some() {
            assert_eq!(pc.storage.model_reader.due(), None);
            return answer;
        }
        pc.storage.open.as_ref()?;
        let due = pc.storage.model_reader.due()?;
        assert!(pc.storage.deadline() <= Some(due), "it would sleep");
        pc.time = pc.time.max(due);
    }
    None
}

fn read(pc: &mut Pc) -> Vec<u8> {
    let Answer::File { bytes } = ask(pc, ModelFileRequest::Open) else {
        panic!("there is no file");
    };
    let mut data = vec![];
    loop {
        match ask(pc, ModelFileRequest::Next) {
            Answer::Part(part) if part.is_empty() => break,
            Answer::Part(part) => {
                assert!(part.len() <= MANY * BLOCK);
                data.extend(part);
            }
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(data.len(), bytes as usize);
    data
}

#[test]
fn the_model_that_runs_is_read() {
    for bytes in [1, BLOCK, 5 * BLOCK + 3, 208 * BLOCK - 1] {
        let model = content(bytes, 3);
        for name in [b"MODEL   GGU", b"MODEL   NRM"] {
            let mut pc = included(name, &model);
            run(&mut pc, Some(""));
            assert_eq!(read(&mut pc), model, "{bytes}");
            assert_eq!(read(&mut pc), model, "from the beginning");
        }
    }
    let mut pc = Pc::new(volume(in_one_piece));
    let model = content(70_000, 4);
    assert!(pc.load("a", &model));
    run(&mut pc, Some("a"));
    assert_eq!(read(&mut pc), model);
}

#[test]
fn no_other_file_is_read() {
    let missing = Answer::Failed(StartProblem::Missing);
    let mut pc = Pc::new(volume(in_one_piece));
    assert!(pc.load("a", &content(3000, 1)));
    for id in [None, Some(""), Some("b"), Some("PRIVATE.BIN")] {
        run(&mut pc, id);
        assert_eq!(ask(&mut pc, ModelFileRequest::Next), missing);
        assert_eq!(ask(&mut pc, ModelFileRequest::Open), missing, "{id:?}");
        assert_eq!(ask(&mut pc, ModelFileRequest::Next), missing);
    }
}

#[test]
fn reading_goes_on_after_a_fault() {
    let model = content(208 * BLOCK, 5);
    for reads in 0..20 {
        let mut pc = included(b"MODEL   GGU", &model);
        run(&mut pc, Some(""));
        pc.disks.0.fails_after = Some(reads);
        assert_eq!(read(&mut pc), model, "{reads}");
    }
}

#[test]
fn a_broken_chain_is_told() {
    let mut pc = included(b"MODEL   GGU", &content(5 * BLOCK, 6));
    link(&mut pc.disks.0, 8, 0);
    run(&mut pc, Some(""));
    ask(&mut pc, ModelFileRequest::Open);
    assert!(matches!(
        ask(&mut pc, ModelFileRequest::Next),
        Answer::Part(_)
    ));
    let mut last = Answer::Part(vec![]);
    for _ in 0..5 {
        last = ask(&mut pc, ModelFileRequest::Next);
        if matches!(last, Answer::Failed(_)) {
            break;
        }
    }
    assert_eq!(last, Answer::Failed(StartProblem::Unreadable));
}

#[test]
fn reading_waits_for_the_stick() {
    let model = content(3000, 7);
    let mut pc = included(b"MODEL   GGU", &model);
    run(&mut pc, Some(""));
    pc.storage
        .disk(evolos_protocol::BlockEvent::Gone { disk: 1 });
    pc.storage.model_file_request(ModelFileRequest::Open);
    assert_eq!(answer(&mut pc), None);
    pc.plug();
    let bytes = model.len() as u32;
    assert_eq!(answer(&mut pc), Some(Answer::File { bytes }));
}

#[test]
fn a_new_choice_runs_at_once() {
    let mut pc = Pc::new(volume(in_one_piece));
    assert!(pc.load("a", &content(3000, 1)));
    run(&mut pc, Some(""));
    pc.storage.take_found();
    pc.choose("missing");
    assert_eq!(pc.storage.take_found(), []);
    pc.choose("a");
    assert_eq!(
        pc.storage.take_found(),
        [ToManager::RunModel { id: "a".into() }]
    );
    run(&mut pc, Some("a"));
    pc.choose("a");
    assert_eq!(pc.storage.take_found(), []);
    pc.choose("");
    assert_eq!(
        pc.storage.take_found(),
        [ToManager::RunModel { id: "".into() }]
    );
}
