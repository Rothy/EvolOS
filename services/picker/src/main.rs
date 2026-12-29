//! Stands between the chat and the models, here, on other computers and on
//! the internet.
#![no_std]
#![no_main]

extern crate alloc;

use core::time::Duration;
use evolos_cell::{Handle, api::Error, now, wait};
use evolos_picker::{Input, Output, Picker};
use evolos_protocol::{
    CloudEvent, CloudRequest, ConnectionEvent, ConnectionRequest, FromManager, Link, MANAGER,
    ModelEvent, ModelRequest, ModelsEvent, ModelsRequest, ROUND, Service, ToManager, VERSION,
};
use serde::{Serialize, de::DeserializeOwned};

evolos_cell::main!(main, heap: 8 << 20);

const RETRY: Duration = Duration::from_millis(10);

struct Cell {
    picker: Picker,
    manager: Link<ToManager, FromManager>,
    chat: Option<Link<ModelEvent, ModelRequest>>,
    models: Option<Link<ModelsEvent, ModelsRequest>>,
    local: Option<Link<ModelRequest, ModelEvent>>,
    network: Option<Link<ConnectionRequest, ConnectionEvent>>,
    cloud: Option<Link<CloudRequest, CloudEvent>>,
}

fn main() {
    let mut cell = Cell {
        picker: Picker::default(),
        manager: Link::new(Handle::given(MANAGER)),
        chat: None,
        models: None,
        local: None,
        network: None,
        cloud: None,
    };
    loop {
        cell.serve_manager();
        for _ in 0..ROUND {
            cell.read(|cell| &mut cell.chat, Input::Chat, Input::ChatLost);
            cell.read(|cell| &mut cell.models, Input::Models, Input::Nothing);
        }
        for _ in 0..ROUND {
            // Otherwise a chat that does not listen would lose its connection.
            if cell.is_chat_behind() {
                break;
            }
            cell.read(|cell| &mut cell.local, Input::Local, Input::LocalLost);
            cell.read(|cell| &mut cell.network, Input::Network, Input::NetworkLost);
            cell.read(|cell| &mut cell.cloud, Input::Cloud, Input::CloudLost);
        }
        cell.handle(Input::Nothing);
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let Some((message, handle)) = self.manager.receive().expect("the manager is gone")
            else {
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
                Service::Model => {
                    self.chat = Some(Link::new(channel));
                    self.handle(Input::ChatConnected);
                }
                Service::Models => self.models = Some(Link::new(channel)),
                Service::LocalModel => {
                    self.local = Some(Link::new(channel));
                    self.handle(Input::LocalConnected);
                }
                Service::Connections => {
                    self.network = Some(Link::new(channel));
                    self.handle(Input::NetworkConnected);
                }
                Service::CloudModels => {
                    self.cloud = Some(Link::new_long(channel));
                    self.handle(Input::CloudConnected);
                }
                _ => {}
            }
        }
    }

    /// Handles one message, if there is one.
    fn read<S, R>(
        &mut self,
        link: fn(&mut Cell) -> &mut Option<Link<S, R>>,
        input: fn(R) -> Input,
        lost: Input,
    ) where
        S: Serialize,
        R: DeserializeOwned,
    {
        let Some(open) = link(self) else {
            return;
        };
        match open.flush().and_then(|()| open.receive()) {
            Ok(Some((message, _))) => self.handle(input(message)),
            Ok(None) => {}
            Err(_) => {
                *link(self) = None;
                self.handle(lost);
            }
        }
    }

    fn handle(&mut self, input: Input) {
        for output in self.picker.handle(input, now()) {
            let lost = match &output {
                Output::Chat(event) => send(&mut self.chat, event).then_some(Input::ChatLost),
                Output::Models(event) => send(&mut self.models, event).then_some(Input::Nothing),
                Output::Local(request) => {
                    send(&mut self.local, request).then_some(Input::LocalLost)
                }
                Output::Network(request) => {
                    send(&mut self.network, request).then_some(Input::NetworkLost)
                }
                Output::Cloud(request) => {
                    send(&mut self.cloud, request).then_some(Input::CloudLost)
                }
            };
            if let Some(lost) = lost {
                self.handle(lost);
            }
        }
    }

    fn is_chat_behind(&self) -> bool {
        self.chat.as_ref().is_some_and(Link::is_behind)
            || self.models.as_ref().is_some_and(Link::is_behind)
    }

    fn sleep(&self) {
        let mut handles = alloc::vec![self.manager.handle()];
        let mut is_behind = self.is_chat_behind();
        handles.extend(self.chat.as_ref().map(Link::handle));
        handles.extend(self.models.as_ref().map(Link::handle));
        if !is_behind {
            handles.extend(self.local.as_ref().map(Link::handle));
            handles.extend(self.network.as_ref().map(Link::handle));
            handles.extend(self.cloud.as_ref().map(Link::handle));
        }
        is_behind |= self.local.as_ref().is_some_and(Link::is_behind)
            || self.network.as_ref().is_some_and(Link::is_behind)
            || self.cloud.as_ref().is_some_and(Link::is_behind);
        let mut limit = self
            .picker
            .deadline()
            .map(|deadline| deadline.saturating_sub(now()));
        if is_behind {
            limit = Some(limit.map_or(RETRY, |limit| limit.min(RETRY)));
        }
        match wait(&handles, limit) {
            Ok(_) | Err(Error::TimedOut) => {}
            Err(error) => panic!("cannot wait: {error:?}"),
        }
    }
}

/// Returns whether the other side is gone, or as good as gone.
fn send<S, R>(link: &mut Option<Link<S, R>>, message: &S) -> bool
where
    S: Serialize,
    R: DeserializeOwned,
{
    let is_lost = link
        .as_mut()
        .is_some_and(|link| link.send(message).is_err());
    if is_lost {
        *link = None;
    }
    is_lost
}
