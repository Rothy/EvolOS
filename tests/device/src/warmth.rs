//! A thermometer on the bus, an HTS221 with the registers that its driver reads.
//! Where they come from: `embedded/parts/src/hts221/SOURCES.md`

use embedded_hal::i2c::Operation;

pub const THERMOMETER: u8 = 0x5F;

/// 20 degrees at 100, 30.5 degrees at 1100. 30 percent at -2000, 80 at 8000. New
/// values are always there.
const REGISTERS: [(u8, u8); 14] = [
    (0x0F, 0xBC),
    (0x27, 3),
    (0x28, 0xB8),
    (0x29, 0x0B),
    (0x30, 60),
    (0x31, 160),
    (0x32, 160),
    (0x33, 244),
    (0x36, 0x30),
    (0x37, 0xF8),
    (0x3A, 0x40),
    (0x3B, 0x1F),
    (0x3C, 100),
    (0x3E, 0x4C),
];
/// The higher byte of the second point.
const LAST: (u8, u8) = (0x3F, 0x04);

/// Answers as the part does at this temperature, in thousandths of a degree.
pub fn answer(steps: &mut [Operation<'_>], temperature: i32) {
    let raw = 100 + (temperature - 20_000) * 1000 / 10_500;
    let [low, high] = (raw as i16).to_le_bytes();
    let known = |register: u8| match register {
        0x2A => low,
        0x2B => high,
        _ => {
            let mut all = REGISTERS.iter().chain([&LAST]);
            all.find(|(one, _)| *one == register)
                .map_or(0, |(_, value)| *value)
        }
    };
    let mut first = 0;
    for step in steps {
        match step {
            // The highest bit only says that more than one is read.
            Operation::Write([register]) => first = *register & 0x7F,
            Operation::Write(_) => {}
            Operation::Read(data) => {
                for (register, byte) in (first..).zip(data.iter_mut()) {
                    *byte = known(register);
                }
            }
        }
    }
}
