//! What views are made of: elements such as text, buttons and cards, drawn in
//! one style. This part knows no view and no kernel.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod font;
pub mod layout;
pub mod markdown;
pub mod paint;
pub mod scene;
pub mod style;
