//! Writes a picture as PNG, without making it smaller.

use evolos_elements::paint::Picture;

/// The longest block that deflate can keep as it is.
const BLOCK: usize = 65_535;

pub fn write(picture: &Picture) -> Vec<u8> {
    let mut lines = Vec::new();
    for line in picture.pixels.chunks(picture.width as usize) {
        lines.push(0);
        lines.extend(
            line.iter()
                .flat_map(|pixel| pixel.to_be_bytes()[1..].to_vec()),
        );
    }
    let mut head = Vec::new();
    head.extend((picture.width as u32).to_be_bytes());
    head.extend((picture.height as u32).to_be_bytes());
    head.extend([8, 2, 0, 0, 0]);

    let mut data = vec![0x78, 0x01];
    let blocks = lines.chunks(BLOCK);
    let last = blocks.len() - 1;
    for (place, block) in blocks.enumerate() {
        let length = block.len() as u16;
        data.push((place == last).into());
        data.extend(length.to_le_bytes());
        data.extend((!length).to_le_bytes());
        data.extend(block);
    }
    data.extend(adler(&lines).to_be_bytes());

    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (name, data) in [(b"IHDR", head), (b"IDAT", data), (b"IEND", Vec::new())] {
        let mut chunk = name.to_vec();
        chunk.extend(&data);
        file.extend((data.len() as u32).to_be_bytes());
        file.extend(&chunk);
        file.extend(crc(&chunk).to_be_bytes());
    }
    file
}

fn adler(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = !0_u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 * (crc & 1));
        }
    }
    !crc
}
