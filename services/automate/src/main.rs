//! One list of things for automations. It holds no key and no address, and
//! reaches a device only by asking the cell `devices`.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::vec::Vec;
use core::time::Duration;
use evolos_automate::{Automation, Note};
use evolos_cell::{Handle, api::Error, log, now, wait};
use evolos_protocol::{
    AutomationEvent, AutomationRequest, ControlEvent, ControlRequest, FromManager, Link, MANAGER,
    ROUND, Service, TaskEvent, TaskRequest, TimeEvent, TimeRequest, ToManager, VERSION,
};

evolos_cell::main!(main, heap: 8 << 20);

const RETRY: Duration = Duration::from_millis(1);
/// For a cell that has not read for [`PATIENCE`], so that it keeps no processor awake.
const LATER: Duration = Duration::from_millis(100);
const PATIENCE: Duration = Duration::from_secs(1);

struct Cell {
    automation: Automation,
    manager: Link<ToManager, FromManager>,
    devices: Option<Link<ControlRequest, ControlEvent>>,
    chat: Option<Link<AutomationEvent, AutomationRequest>>,
    tasks: Option<Link<TaskRequest, TaskEvent>>,
    clock: Option<Link<TimeRequest, TimeEvent>>,
    /// Since when somebody has read nothing of what waits for them.
    behind_since: Option<Duration>,
}

fn main() {
    let mut cell = Cell {
        automation: Automation::default(),
        manager: Link::new(Handle::given(MANAGER)),
        devices: None,
        chat: None,
        tasks: None,
        clock: None,
        behind_since: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_devices();
        cell.serve_chat();
        cell.serve_tasks();
        cell.serve_clock();
        // First, because it can have something for the others, and then all sleep.
        write(cell.automation.look(now()));
        cell.ask_devices();
        cell.tell_chat();
        cell.tell_tasks();
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let message = self.manager.receive().expect("the manager is gone");
            let Some((message, handle)) = message else {
                break;
            };
            let (
                FromManager::Connect {
                    service,
                    version: VERSION,
                },
                Some(channel),
            ) = (message, handle)
            else {
                continue;
            };
            match service {
                Service::Control => {
                    self.devices = Some(Link::new(channel));
                    self.automation.devices_connected(now());
                }
                Service::Automation => {
                    self.chat = Some(Link::new(channel));
                    self.automation.chat_connected(now());
                }
                Service::TasksOf(_) => {
                    self.tasks = Some(Link::new(channel));
                    self.automation.tasks_connected();
                }
                Service::Time => self.clock = Some(Link::new(channel)),
                _ => {}
            }
        }
    }

    fn serve_devices(&mut self) {
        for _ in 0..ROUND {
            match self.devices.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => write(self.automation.devices(event, now())),
                Some(Err(_)) => self.lose_devices(),
                _ => break,
            }
        }
    }

    /// The next request waits until the chat has all answers.
    fn serve_chat(&mut self) {
        for _ in 0..ROUND {
            self.tell_chat();
            let chat = self.chat.as_mut().filter(|chat| !chat.is_behind());
            match chat.map(Link::receive) {
                Some(Ok(Some((request, _)))) => write(self.automation.chat(request, now())),
                Some(Err(_)) => self.lose_chat(),
                _ => break,
            }
        }
    }

    fn serve_tasks(&mut self) {
        for _ in 0..ROUND {
            match self.tasks.as_mut().map(Link::receive) {
                Some(Ok(Some((event, _)))) => self.automation.tasks(event),
                Some(Err(_)) => self.tasks = None,
                _ => break,
            }
        }
    }

    /// Without it, the time goes on as it was known last.
    fn serve_clock(&mut self) {
        for _ in 0..ROUND {
            match self.clock.as_mut().map(Link::receive) {
                Some(Ok(Some((TimeEvent::Time { started, .. }, _)))) => {
                    self.automation.set_clock(started, now());
                }
                Some(Err(_)) => self.clock = None,
                _ => break,
            }
        }
    }

    fn tell_tasks(&mut self) {
        let Some(tasks) = &mut self.tasks else {
            return;
        };
        let mut result = tasks.flush();
        while result.is_ok()
            && !tasks.is_behind()
            && let Some(request) = self.automation.next_for_tasks()
        {
            result = tasks.send(&request);
            self.behind_since = None;
        }
        if result.is_err() {
            self.tasks = None;
        }
    }

    fn ask_devices(&mut self) {
        let Some(devices) = &mut self.devices else {
            return;
        };
        let mut result = devices.flush();
        // A state is never cut in two, and all of it has room in the link.
        while result.is_ok()
            && (!devices.is_behind() || self.automation.is_keeping())
            && let Some(request) = self.automation.next_for_devices()
        {
            result = devices.send(&request);
            self.behind_since = None;
        }
        if result.is_err() {
            self.lose_devices();
        }
    }

    fn tell_chat(&mut self) {
        let Some(chat) = &mut self.chat else {
            return;
        };
        let mut result = chat.flush();
        // A group or a net is never cut in two, and all of it has room in the link.
        while result.is_ok()
            && (!chat.is_behind() || self.automation.is_telling_group())
            && let Some(event) = self.automation.next_for_chat(now())
        {
            result = chat.send(&event);
            self.behind_since = None;
        }
        if result.is_err() {
            self.lose_chat();
        }
    }

    fn lose_devices(&mut self) {
        log!("device management is gone");
        self.devices = None;
        self.automation.devices_lost(now());
    }

    fn lose_chat(&mut self) {
        self.chat = None;
        self.automation.chat_lost(now());
    }

    fn sleep(&mut self) {
        let is_telling = self.chat.as_ref().is_some_and(Link::is_behind);
        let is_behind = is_telling
            || self.devices.as_ref().is_some_and(Link::is_behind)
            || self.tasks.as_ref().is_some_and(Link::is_behind);
        let since = is_behind.then(|| self.behind_since.unwrap_or_else(now));
        self.behind_since = since;
        let limit = since.map(|since| {
            let is_slow = now().saturating_sub(since) >= PATIENCE;
            if is_slow { LATER } else { RETRY }
        });
        let count = self.automation.deadline();
        let count = count.map(|at| at.saturating_sub(now()));
        let limit = limit.into_iter().chain(count).min();
        let mut handles = Vec::from([self.manager.handle()]);
        handles.extend(self.devices.as_ref().map(Link::handle));
        handles.extend(self.chat.as_ref().filter(|_| !is_telling).map(Link::handle));
        handles.extend(self.tasks.as_ref().map(Link::handle));
        handles.extend(self.clock.as_ref().map(Link::handle));
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

fn write(note: Option<Note>) {
    if let Some(note) = note {
        log!("{note}");
    }
}
