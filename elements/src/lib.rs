//! What views are made of: elements such as text, buttons and cards, drawn in
//! one style. This part knows no view and no kernel.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod choices;
pub mod content;
pub mod editor;
pub mod emoji;
pub mod field;
mod fill;
pub mod fit;
pub mod flow;
pub mod font;
pub mod icon;
pub mod layout;
pub mod list;
pub mod markdown;
pub mod names;
pub mod outline;
mod overlay;
pub mod paint;
pub mod pixels;
pub mod scene;
pub mod select;
mod shadow;
pub mod style;
mod svg;
mod symbols;
#[cfg(test)]
mod tests;
mod tile;
