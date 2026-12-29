//! Numbers in messages of the card. The lowest byte comes first.

use alloc::vec::Vec;

/// Builds a message.
#[derive(Default)]
pub struct Bytes(pub Vec<u8>);

impl Bytes {
    pub fn u8(self, value: u8) -> Self {
        self.put(&[value])
    }

    pub fn u16(self, value: u16) -> Self {
        self.put(&value.to_le_bytes())
    }

    pub fn u32(self, value: u32) -> Self {
        self.put(&value.to_le_bytes())
    }

    pub fn u64(self, value: u64) -> Self {
        self.put(&value.to_le_bytes())
    }

    pub fn all(self, values: &[u32]) -> Self {
        values.iter().fold(self, |bytes, value| bytes.u32(*value))
    }

    pub fn put(mut self, data: &[u8]) -> Self {
        self.0.extend(data);
        self
    }

    pub fn zeros(mut self, count: usize) -> Self {
        self.0.resize(self.0.len() + count, 0);
        self
    }

    /// Fills up with zeros.
    pub fn until(mut self, length: usize) -> Self {
        debug_assert!(self.0.len() <= length);
        self.0.resize(length, 0);
        self
    }
}

pub fn u16_at(data: &[u8], offset: usize) -> Option<u16> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u16::from_le_bytes(*bytes))
}

pub fn u32_at(data: &[u8], offset: usize) -> Option<u32> {
    let bytes = data.get(offset..)?.first_chunk()?;
    Some(u32::from_le_bytes(*bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_back() {
        let bytes = Bytes::default().u8(1).u16(0x203).all(&[0x0405_0607]);
        let data = bytes.u64(9).until(20).0;
        assert_eq!(data[..7], [1, 3, 2, 7, 6, 5, 4]);
        assert_eq!(u16_at(&data, 1), Some(0x203));
        assert_eq!(u32_at(&data, 3), Some(0x0405_0607));
        assert_eq!((data[7], data.len()), (9, 20));
        assert_eq!(u32_at(&data, 17), None);
        assert_eq!(u16_at(&data, 99), None);
    }
}
