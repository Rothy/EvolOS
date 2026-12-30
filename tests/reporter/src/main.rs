//! Takes the place of the cell `automate` in a boot test, because nothing in EvolOS
//! has tasks yet. The first time, it adds two and says one of them again and again,
//! faster than it may. After a restart, it logs what is known about them, and the
//! reason of one is gone.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{format, string::String, vec, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, log, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, NewTask, Service, TaskEvent, TaskRequest, TaskState, TaskTag,
    ToManager, VERSION,
};

evolos_cell::main!(main, heap: 1 << 20);

const BATTERY: &str = "battery of the window contact";
const INVERTER: &str = "inverter is silent";
const HOUR: Duration = Duration::from_secs(3600);
/// More than a part may say at once, and fewer than can wait in a channel.
const AGAIN: u32 = 200;

fn main() {
    let mut manager: Link<ToManager, FromManager> = Link::new(Handle::given(MANAGER));
    let mut tasks: Option<Link<TaskRequest, TaskEvent>> = None;
    let mut known: Vec<(String, TaskState)> = Vec::new();
    loop {
        while let Some((message, handle)) = manager.receive().expect("the manager is gone") {
            if let (
                FromManager::Connect {
                    service: Service::TasksOf(_),
                    version: VERSION,
                },
                Some(channel),
            ) = (message, handle)
            {
                log!("reporter: connected");
                known.clear();
                tasks = Some(Link::new(channel));
            }
        }
        let is_gone = tasks.as_mut().is_some_and(|tasks| serve(tasks, &mut known));
        if is_gone {
            log!("reporter: the tasks are gone");
            tasks = None;
        }
        let mut handles = vec![manager.handle()];
        handles.extend(tasks.as_ref().map(Link::handle));
        wait(&handles, None).expect("something happens");
    }
}

/// Returns whether the other side is gone.
fn serve(tasks: &mut Link<TaskRequest, TaskEvent>, known: &mut Vec<(String, TaskState)>) -> bool {
    loop {
        match tasks.receive() {
            Ok(Some((TaskEvent::Known { key, state }, _))) => {
                let old = known.iter_mut().find(|(one, _)| *one == key);
                match old {
                    // It hears the same after each time that it says something.
                    Some((_, before)) if *before == state => continue,
                    Some((_, before)) => *before = state,
                    None => known.push((key.clone(), state)),
                }
                log!("reporter: knows the {key}: {state:?}");
            }
            Ok(Some((TaskEvent::Ready, _))) => begin(tasks, known),
            Ok(Some((TaskEvent::Refused { key, problem }, _))) => {
                log!("reporter: refused the {key}: {problem:?}");
            }
            Ok(None) => return false,
            Err(_) => return true,
        }
    }
}

fn begin(tasks: &mut Link<TaskRequest, TaskEvent>, known: &[(String, TaskState)]) {
    let mut send = |request| tasks.send(&request).expect("there is room");
    if known.is_empty() {
        send(TaskRequest::Put(inverter()));
        for count in 0..=AGAIN {
            send(TaskRequest::Put(battery(count)));
        }
        log!("reporter: said the same {AGAIN} times");
    } else if known.iter().any(|(key, _)| key == INVERTER) {
        let key = INVERTER.into();
        send(TaskRequest::Close { key });
        log!("reporter: the inverter answers again");
    }
}

fn battery(count: u32) -> NewTask {
    NewTask {
        key: BATTERY.into(),
        title: "Change the battery of the window contact".into(),
        text: format!("The battery is almost empty. Said again: {count}"),
        step: "Put a new battery of the kind CR2032 into the contact.".into(),
        thing: "Window contact in the kitchen".into(),
        tags: vec![TaskTag::Operator],
        ago: Duration::ZERO,
        until: None,
    }
}

fn inverter() -> NewTask {
    NewTask {
        key: INVERTER.into(),
        title: "The inverter has sent nothing for an hour".into(),
        text: String::new(),
        step: "Check its display.".into(),
        thing: "Inverter".into(),
        tags: vec![TaskTag::Operator],
        ago: HOUR,
        until: None,
    }
}
