use super::*;
use crate::fake::{Behavior, Fake, Namespace, content};
use evolos_cell::fake::Ram;

const NOTHING: Option<&Ram> = None;

fn read(disk: u32, block: u64) -> BlockRequest {
    BlockRequest::Read { disk, block }
}

#[test]
fn a_loss_only_concerns_its_own_controller() {
    let two = Behavior {
        namespaces: vec![Namespace::default(); 2],
        ..Behavior::default()
    };
    let fakes = [Fake::new(two), Fake::new(Behavior::default())];
    let mut disks = Disks::default();
    for (index, fake) in fakes.iter().enumerate() {
        let (controller, about) = fake.start().unwrap();
        let new = disks.add(format!("card {index}"), controller, about);
        assert_eq!(new.count(), 2 - index);
    }
    let numbers = |disks: &Disks<_, _, _>| -> Vec<u32> {
        let numbers = disks.all().map(|event| match event {
            BlockEvent::Disk {
                disk,
                blocks,
                name,
                read_only: true,
                inside: Some(InnerDisk { number, block: 512 }),
            } => {
                assert_eq!((blocks, &*name), (1000, "Fast Disk 1"));
                assert_eq!(number, disk);
                disk
            }
            other => panic!("{other:?}"),
        });
        numbers.collect()
    };
    assert_eq!(numbers(&disks), [1, 2, 3]);
    for (disk, namespace) in [(1, 1), (2, 2), (3, 1)] {
        let expected = BlockEvent::Data(content(namespace, 9));
        assert_eq!(disks.answer(&read(disk, 9)), (expected, None));
    }
    fakes[0].is_silent.set(true);
    let (answer, loss) = disks.answer(&read(2, 0));
    assert_eq!(answer, BlockEvent::Failed);
    let loss = loss.unwrap();
    assert_eq!(loss.disks, [1, 2]);
    assert!(loss.reason.starts_with("card 0 does not answer to"));
    assert_eq!(numbers(&disks), [3]);
    assert_eq!(disks.answer(&read(1, 0)), (BlockEvent::Failed, None));
    assert!(matches!(
        disks.answer(&read(3, 0)),
        (BlockEvent::Data(_), None)
    ));
    assert_eq!(disks.switch_off(), ["card 0"]);
}

#[test]
fn nothing_is_written_to_a_disk_that_nobody_opened() {
    let fake = Fake::new(Behavior::default());
    let (controller, about) = fake.start().unwrap();
    let mut disks = Disks::default();
    let _ = disks.add("card".into(), controller, about);
    let before = fake.commands.borrow().len();
    let write = BlockRequest::Write {
        disk: 1,
        block: 0,
        data: vec![0; 512],
    };
    assert_eq!(disks.answer(&write), (BlockEvent::Failed, None));
    let write_many = BlockRequest::WriteMany {
        disk: 1,
        block: 0,
        count: 1,
    };
    for refused in [BlockRequest::Share, write_many.clone()] {
        assert_eq!(disks.answer(&refused), (BlockEvent::Failed, None));
    }
    let flush = BlockRequest::Flush { disk: 1 };
    assert_eq!(disks.answer(&flush), (BlockEvent::Done, None));
    for nonsense in [read(0, 0), read(2, 0), read(1, 1000), read(1, u64::MAX)] {
        assert_eq!(disks.answer(&nonsense), (BlockEvent::Failed, None));
    }
    for number in [0, 1, 2] {
        for request in [&read(1, 0), &write, &write_many, &flush] {
            let answer = disks.answer_owner(number, request, Some(&Ram::new(1 << 16, 0)));
            assert_eq!(answer, (BlockEvent::Failed, None));
        }
    }
    assert_eq!(fake.commands.borrow().len(), before);
}

fn chosen(number: u32) -> ChosenDisk {
    ChosenDisk {
        number,
        bytes: 512_000,
        name: "Fast Disk 1".into(),
    }
}

#[test]
fn only_exactly_the_chosen_disk_opens() {
    let large = Namespace {
        shift: 12,
        ..Namespace::default()
    };
    let fake = Fake::new(Behavior {
        namespaces: vec![Namespace::default(), large],
        ..Behavior::default()
    });
    let (controller, about) = fake.start().unwrap();
    let mut disks = Disks::default();
    let _ = disks.add("card".into(), controller, about);
    let wrong = [
        chosen(0),
        chosen(2),
        chosen(3),
        ChosenDisk {
            bytes: 512_512,
            ..chosen(1)
        },
        ChosenDisk {
            name: "Fast Disk".into(),
            ..chosen(1)
        },
        ChosenDisk {
            bytes: 4_096_000,
            ..chosen(2)
        },
    ];
    for wrong in wrong {
        assert_eq!(disks.open(&wrong), None, "{wrong:?}");
    }
    assert_eq!(disks.all().count(), 2);
    let (number, event) = disks.open(&chosen(1)).unwrap();
    assert!(matches!(
        event,
        BlockEvent::Disk {
            disk: 3,
            read_only: false,
            ..
        }
    ));
    assert_eq!(number, 3);
    for again in [1, 3] {
        assert_eq!(disks.open(&chosen(again)), None);
    }
}

#[test]
fn an_opened_disk_belongs_to_its_connection_only() {
    let two = Behavior {
        namespaces: vec![Namespace::default(); 2],
        ..Behavior::default()
    };
    let fake = Fake::new(two);
    let (controller, about) = fake.start().unwrap();
    let mut disks = Disks::default();
    let _ = disks.add("card".into(), controller, about);
    let (number, _) = disks.open(&chosen(2)).unwrap();
    let shared = Ram::new(MANY_BLOCKS * BLOCK, 0);
    let words = MANY_BLOCKS * BLOCK / 8;
    (0..words).for_each(|index| shared.write(index * 8, index as u64 * 3));
    let many = |disk, block, count| BlockRequest::WriteMany { disk, block, count };
    let one = |disk, block, bytes| BlockRequest::Write {
        disk,
        block,
        data: vec![7; bytes],
    };
    let before = fake.commands.borrow().len();
    for refused in [
        many(1, 0, 1),
        many(2, 0, 1),
        many(number, 0, 0),
        many(number, 0, 129),
        many(number, 990, 11),
        many(number, u64::MAX, 2),
        one(1, 0, 512),
        one(number, 1000, 512),
        one(number, 0, 511),
        one(number, 0, 1024),
        read(1, 0),
        BlockRequest::Flush { disk: 1 },
        BlockRequest::Share,
    ] {
        let answer = disks.answer_owner(number, &refused, Some(&shared));
        assert_eq!(answer, (BlockEvent::Failed, None), "{refused:?}");
    }
    let without_memory = disks.answer_owner(number, &many(number, 0, 1), NOTHING);
    assert_eq!(without_memory.0, BlockEvent::Failed);
    for hidden in [2, number] {
        assert_eq!(disks.answer(&read(hidden, 0)).0, BlockEvent::Failed);
    }
    assert_eq!(fake.commands.borrow().len(), before);

    let end = many(number, 872, 128);
    let flush = BlockRequest::Flush { disk: number };
    for request in [end, one(number, 3, 512), flush] {
        let answer = disks.answer_owner(number, &request, Some(&shared));
        assert_eq!(answer, (BlockEvent::Done, None));
    }
    (0..words).for_each(|index| shared.write(index * 8, 0_u64));
    let back = BlockRequest::ReadMany {
        disk: number,
        block: 872,
        count: 128,
    };
    let answer = disks.answer_owner(number, &back, Some(&shared));
    assert_eq!(answer, (BlockEvent::Done, None));
    assert!((0..words).all(|index| shared.read::<u64>(index * 8) == index as u64 * 3));

    let closed = disks.close(number);
    assert!(matches!(
        closed,
        Some(BlockEvent::Disk {
            disk: 4,
            read_only: true,
            ..
        })
    ));
    assert_eq!(disks.close(number), None);
    let late = disks.answer_owner(number, &one(number, 3, 512), NOTHING);
    assert_eq!(late.0, BlockEvent::Failed);
    let new = BlockEvent::Data(vec![7; 512]);
    assert_eq!(disks.answer(&read(4, 3)).0, new);
    for block in [2, 4, 871] {
        let old = BlockEvent::Data(content(2, block));
        assert_eq!(disks.answer(&read(4, block)).0, old);
    }
    for block in 0..1000 {
        let other = BlockEvent::Data(content(1, block));
        assert_eq!(disks.answer(&read(1, block)).0, other);
    }
}

#[test]
fn a_lost_controller_also_takes_its_opened_disk() {
    let fake = Fake::new(Behavior::default());
    let (controller, about) = fake.start().unwrap();
    let mut disks = Disks::default();
    let _ = disks.add("card".into(), controller, about);
    let (number, _) = disks.open(&chosen(1)).unwrap();
    fake.is_silent.set(true);
    let flush = BlockRequest::Flush { disk: number };
    let (answer, loss) = disks.answer_owner(number, &flush, NOTHING);
    assert_eq!(answer, BlockEvent::Failed);
    assert_eq!(loss.unwrap().disks, [number]);
    assert_eq!(disks.close(number), None);
}
