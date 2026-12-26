//! Asks servers which models they have.

use crate::{Output, http, openai};
use alloc::{collections::VecDeque, vec::Vec};
use core::{net::SocketAddrV4, time::Duration};
use evolos_protocol::{ConnectionRequest, ModelsEvent, RemoteModel, Server};

/// Leaves connections for the answer.
const AT_ONCE: usize = 4;
const MOST_WAITING: usize = 32;
const LIMIT: Duration = Duration::from_secs(5);
const LONGEST_LIST: usize = 256 << 10;

struct Lookup {
    id: u32,
    server: SocketAddrV4,
    until: Duration,
    response: http::Response,
    list: Vec<u8>,
}

#[derive(Default)]
pub struct Lookups {
    waiting: VecDeque<SocketAddrV4>,
    active: Vec<Lookup>,
    /// The search found everything, the user waits for the last answers.
    is_last: bool,
}

impl Lookups {
    pub fn add(&mut self, server: SocketAddrV4) {
        let is_known = self.waiting.contains(&server)
            || self.active.iter().any(|lookup| lookup.server == server);
        if !is_known && self.waiting.len() < MOST_WAITING {
            self.waiting.push_back(server);
        }
    }

    pub fn search_is_over(&mut self) {
        self.is_last = true;
    }

    pub fn deadline(&self) -> Option<Duration> {
        self.active.iter().map(|lookup| lookup.until).min()
    }

    /// Starts what waits and gives up on what takes too long.
    pub fn go_on(&mut self, now: Duration, ids: &mut u32, outputs: &mut Vec<Output>) {
        while let Some(late) = self.active.iter().position(|lookup| now >= lookup.until) {
            self.end(late, false, outputs);
        }
        while self.active.len() < AT_ONCE
            && let Some(server) = self.waiting.pop_front()
        {
            *ids += 1;
            self.active.push(Lookup {
                id: *ids,
                server,
                until: now + LIMIT,
                response: http::Response::default(),
                list: Vec::new(),
            });
            let open = ConnectionRequest::Open {
                id: *ids,
                to: server,
            };
            outputs.push(Output::Network(open));
        }
        if self.is_last && self.active.is_empty() {
            self.is_last = false;
            outputs.push(Output::Models(ModelsEvent::Searched));
        }
    }

    pub fn opened(&mut self, id: u32, outputs: &mut Vec<Output>) {
        if let Some(lookup) = self.active.iter().find(|lookup| lookup.id == id) {
            let data = http::get(lookup.server, openai::MODELS);
            outputs.push(Output::Network(ConnectionRequest::Send { id, data }));
        }
    }

    pub fn data(&mut self, id: u32, data: &[u8], outputs: &mut Vec<Output>) {
        let Some(index) = self.active.iter().position(|lookup| lookup.id == id) else {
            return;
        };
        let lookup = &mut self.active[index];
        match lookup.response.add(data) {
            Ok(content) if lookup.list.len() + content.len() <= LONGEST_LIST => {
                lookup.list.extend(content);
                if lookup.response.is_over() {
                    self.end(index, true, outputs);
                }
            }
            _ => self.end(index, false, outputs),
        }
    }

    pub fn closed(&mut self, id: u32, outputs: &mut Vec<Output>) {
        if let Some(index) = self.active.iter().position(|lookup| lookup.id == id) {
            let is_complete = self.active[index].response.may_end();
            self.end(index, is_complete, outputs);
        }
    }

    pub fn network_lost(&mut self, outputs: &mut Vec<Output>) {
        while !self.active.is_empty() {
            self.end(0, false, outputs);
        }
        for server in self.waiting.drain(..) {
            let answers = false;
            outputs.push(Output::Models(ModelsEvent::Server { server, answers }));
        }
    }

    /// Nobody wants to know any more.
    pub fn stop(&mut self, outputs: &mut Vec<Output>) {
        for Lookup { id, .. } in self.active.drain(..) {
            outputs.push(Output::Network(ConnectionRequest::Close { id }));
        }
        *self = Lookups::default();
    }

    fn end(&mut self, index: usize, is_complete: bool, outputs: &mut Vec<Output>) {
        let Lookup {
            id, server, list, ..
        } = self.active.remove(index);
        outputs.push(Output::Network(ConnectionRequest::Close { id }));
        let names = is_complete.then(|| openai::models(&list)).flatten();
        let answers = names.is_some();
        for name in names.into_iter().flatten() {
            let server = Server::Computer(server);
            let model = RemoteModel { server, name };
            outputs.push(Output::Models(ModelsEvent::Found(model)));
        }
        outputs.push(Output::Models(ModelsEvent::Server { server, answers }));
    }
}
