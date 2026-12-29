//! What this computer keeps about its unit for itself, as it is in `UNIT.DAT`:
//! docs/adr/0073-operate-another-evolos.md
//!
//! The first byte is 1. After it comes `(unit: [u8; 16], Vec<(u8, Vec<u8>)>)` in the
//! form of postcard: the id of the unit, and sections with a number and their
//! bytes. Section 1 is `(RemoteChoice, was_asked: bool)`. A section with another
//! number is from a newer EvolOS and stays as it is, byte for byte.
//!
//! Not built yet: [`crate::OnStick`] has the functions that others use.
