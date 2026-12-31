//! The music on a stick: opens its view, and does what a sentence says about
//! it. The music goes on behind every other view.

use alloc::vec::Vec;
use evolos_player_view::{Action as Change, Order, Wish, wish};
use evolos_protocol::{OwnFilesEvent, PlayerState};

use crate::app::{Action, App, Effect, View};

/// What the other cells say.
impl App {
    pub fn own_files_connected(&mut self) {
        self.player.files_connected();
    }

    pub fn own_files_lost(&mut self) {
        self.player.files_lost();
    }

    pub fn own_files(&mut self, event: OwnFilesEvent) {
        self.player.files_event(event);
    }

    pub fn player_connected(&mut self) {
        self.player.player_connected();
    }

    pub fn player(&mut self, state: PlayerState) {
        self.player.player_state(state);
    }
}

impl App {
    pub(crate) fn is_at_music(&self) -> bool {
        self.view == View::Music && self.question.is_none()
    }

    pub(crate) fn open_music(&mut self) {
        self.show(View::Music);
        self.player.begin();
    }

    /// Does what a person chose in the view.
    pub(crate) fn change_music(&mut self, change: Change) {
        self.player.act(change);
        match change {
            Change::Close => self.lead_back(self.before_music),
            Change::ShowCells => self.act(Action::ToggleCells),
            _ => {}
        }
    }

    pub(crate) fn orders_of_player(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        for order in self.player.take_orders() {
            match order {
                Order::Files(request) => effects.push(Effect::OwnFiles(request)),
                Order::Player(request) => effects.push(Effect::Player(request)),
                Order::Volume { volume, is_last } => self.setup.play_at(volume, is_last),
            }
        }
        effects
    }

    /// What the sentence means, if it is about music that is here.
    pub(crate) fn music_wish(&self, text: &str) -> Option<Wish> {
        // Without the player, there is nothing to pause or to go on with.
        let has_player = self.has_part_for(Action::OpenMusic);
        wish(text, self.player.is_open()).filter(|wish| match wish {
            Wish::Show => true,
            _ if !has_player => false,
            Wish::Play(name) => self.player.has(name),
            _ => true,
        })
    }

    pub(crate) fn follow_music(&mut self, wish: &Wish) {
        if *wish == Wish::Show {
            // Offers the player first if it is not installed.
            return self.act(Action::OpenMusic);
        }
        self.hint = self.player.follow(wish).err().map(|it| (it.into(), true));
    }
}

#[cfg(test)]
pub(crate) mod tests;
