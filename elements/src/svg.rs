//! Reads the data of an SVG path, such as `M 0 0 L 10 0 Z`.

use alloc::{string::String, vec::Vec};

use crate::outline::Step;

pub fn read(_data: &str) -> Result<Vec<Step>, String> {
    Ok(Vec::new())
}
