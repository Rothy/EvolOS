//! The fonts of EvolOS for all pages. A cell has no fonts of a system.

use std::sync::Arc;

use parley::{
    FontContext,
    fontique::{Blob, Collection, CollectionOptions, GenericFamily, SourceCache},
};

const TEXT: &[u8] = include_bytes!("../../../elements/assets/AtkinsonHyperlegibleNext-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../../elements/assets/AtkinsonHyperlegibleNext-Bold.ttf");
const CODE: &[u8] = include_bytes!("../../../elements/assets/AtkinsonHyperlegibleMono-Regular.ttf");

pub fn own() -> FontContext {
    use GenericFamily::{Monospace, SansSerif, Serif, SystemUi};
    let options = CollectionOptions {
        shared: false,
        system_fonts: false,
    };
    let mut collection = Collection::new(options);
    let mut add = |font: &'static [u8], uses: &[GenericFamily]| {
        for (family, _) in collection.register_fonts(Blob::new(Arc::new(font)), None) {
            for usage in uses {
                collection.append_generic_families(*usage, [family].into_iter());
            }
        }
    };
    add(TEXT, &[SansSerif, Serif, SystemUi]);
    add(BOLD, &[]);
    add(CODE, &[Monospace]);
    add(blitz_dom::BULLET_FONT, &[]);
    FontContext {
        collection,
        source_cache: SourceCache::default(),
    }
}
