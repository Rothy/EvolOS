//! Shows one web page. Speaks the language of `evolos_protocol::view`, so the
//! program with the window does not know what draws the page.

mod fonts;
mod forms;
mod page;
mod reading;
mod scripts;
mod view;
mod wishes;

pub use view::View;

/// What draws the pages, with the commit it was built from.
pub const ENGINE: &str = concat!("Blitz ", env!("BLITZ"));
