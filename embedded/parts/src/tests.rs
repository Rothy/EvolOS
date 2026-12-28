use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};

use std::vec::Vec;

use super::*;
use hts221::{Measured, Sensor};

/// Parts with registers. Nothing answers at any other address.
struct Fake {
    parts: Vec<(u8, [u8; 256])>,
    /// A wire that something holds, so nobody can talk.
    held: bool,
    tries: usize,
    written: Vec<(u8, Vec<u8>)>,
}

impl ErrorType for Fake {
    type Error = ErrorKind;
}

impl I2c for Fake {
    fn transaction(&mut self, address: u8, steps: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        self.tries += 1;
        if self.held {
            return Err(ErrorKind::Bus);
        }
        let (_, registers) = self
            .parts
            .iter_mut()
            .find(|(own, _)| *own == address)
            .ok_or(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address))?;
        let mut register = 0;
        for step in steps {
            match step {
                // For the HTS221, the highest bit is not part of the number.
                Operation::Write([only]) if address == 0x5F => {
                    register = usize::from(only & 0x7F);
                }
                Operation::Write([only]) => register = usize::from(*only),
                Operation::Write(data) => {
                    self.written.push((address, data.to_vec()));
                    registers[usize::from(data[0])] = data[1];
                    // The FBM320 starts again without an answer.
                    if address == 0x6D && data[0] == 0xE0 {
                        return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Data));
                    }
                }
                Operation::Read(data) => {
                    for (at, byte) in data.iter_mut().enumerate() {
                        *byte = registers[register + at];
                    }
                }
            }
        }
        Ok(())
    }
}

fn bus(parts: &[(u8, &[(u8, u8)])]) -> Fake {
    let parts = parts.iter().map(|(address, values)| {
        let mut registers = [0; 256];
        for (register, value) in *values {
            registers[usize::from(*register)] = *value;
        }
        (*address, registers)
    });
    Fake {
        parts: parts.collect(),
        written: Vec::new(),
        held: false,
        tries: 0,
    }
}

/// 20 degrees at 100, 30.5 degrees at 1100. 30 percent at -2000, 80 at 8000.
/// A temperature above 31 degrees needs the bits from the other register.
const CALIBRATION: [(u8, u8); 13] = [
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
    (0x3F, 0x04),
    (0x0F, 0xBC),
    (0x27, 3),
];

fn sensor(more: &[(u8, u8)]) -> Fake {
    let all: Vec<_> = CALIBRATION.iter().chain(more).copied().collect();
    bus(&[(0x5F, &all)])
}

#[test]
fn finds_known_parts_and_says_how_sure_it_is() {
    let mut bus = bus(&[
        (0x23, &[]),
        (0x5F, &[(0x0F, 0xBC)]),
        // Another part with the address of the MPU6050.
        (0x68, &[(0x75, 0x12)]),
        (0x44, &[]),
    ]);
    let found: Vec<_> = search(&mut bus)
        .map(|(known, sure)| (known.name, sure))
        .collect();
    assert_eq!(found, [("HTS221", Sure::Certain), ("BH1750", Sure::Likely)]);
    assert_eq!(bus.written, [], "searching must not change anything");
}

#[test]
fn a_held_wire_costs_only_one_try() {
    let mut bus = with_screen();
    bus.held = true;
    assert_eq!(search(&mut bus).count(), 0);
    assert_eq!(bus.tries, 1);
}

#[test]
fn no_two_parts_look_the_same() {
    for (index, one) in KNOWN.iter().enumerate() {
        for other in &KNOWN[index + 1..] {
            assert!(one.address != other.address || one.identity != other.identity);
        }
    }
}

#[test]
fn the_hts221_measures_between_and_beyond_its_points() {
    for (raw, temperature) in [(100, 20_000), (1100, 30_500), (600, 25_250), (-900, 9_500)] {
        let [low, high] = i16::to_le_bytes(raw);
        // 3000 is in the middle between -2000 and 8000.
        let mut bus = sensor(&[(0x28, 0xB8), (0x29, 0x0B), (0x2A, low), (0x2B, high)]);
        let started = Sensor::start(&mut bus).unwrap();
        assert_eq!(bus.written, [(0x5F, vec![0x20, 0x85])]);
        let measured = Measured {
            temperature,
            humidity: 55_000,
        };
        assert_eq!(started.read(&mut bus), Ok(Some(measured)));
    }
}

#[test]
fn the_hts221_uses_all_bits_of_its_calibration() {
    // 256 and 512 eighths more: 52 and 94.5 degrees.
    let mut bus = sensor(&[(0x35, 0b1001), (0x2A, 0x4C), (0x2B, 0x04)]);
    let started = Sensor::start(&mut bus).unwrap();
    assert_eq!(started.read(&mut bus).unwrap().unwrap().temperature, 94_500);
}

#[test]
fn the_hts221_never_says_an_impossible_humidity() {
    for (raw, humidity) in [(i16::MAX, 100_000), (i16::MIN, 0)] {
        let [low, high] = raw.to_le_bytes();
        let mut bus = sensor(&[(0x28, low), (0x29, high)]);
        let started = Sensor::start(&mut bus).unwrap();
        assert_eq!(started.read(&mut bus).unwrap().unwrap().humidity, humidity);
    }
}

#[test]
fn a_broken_or_silent_hts221_gives_no_value() {
    // The same raw value for both points.
    let mut broken = sensor(&[(0x3E, 100), (0x3F, 0)]);
    assert!(Sensor::start(&mut broken).is_err());
    assert!(Sensor::start(&mut bus(&[])).is_err());
    let mut old = sensor(&[(0x27, 1)]);
    let started = Sensor::start(&mut old).unwrap();
    assert_eq!(started.read(&mut old), Ok(None));
    assert!(started.read(&mut bus(&[])).is_err());
}

#[test]
fn a_value_is_rounded_to_one_digit() {
    for (thousandths, text) in [
        (21_449, "21.4 %"),
        (21_450, "21.5 %"),
        (-49, "0.0 %"),
        (-50, "-0.1 %"),
        (-1_250, "-1.3 %"),
        (i32::MIN, "-2147483.6 %"),
    ] {
        let value = Value {
            what: "",
            unit: "%",
            thousandths,
        };
        assert_eq!(value.to_string(), text);
    }
}

/// What the screen shows, one text line for two lines of dots.
fn seen(bus: &Fake) -> Vec<String> {
    let data: Vec<u8> = bus
        .written
        .iter()
        .filter(|(address, data)| *address == 0x3C && data[0] == 0x40)
        .flat_map(|(_, data)| data[1..].to_vec())
        .collect();
    let last = &data[data.len() - 1024..];
    let lit = |x: usize, y: usize| last[y / 8 * 128 + x] >> (y % 8) & 1 == 1;
    lines(lit)
}

/// The same for a picture that is sent row by row.
fn rows(dots: &[u8]) -> Vec<String> {
    lines(|x, y| dots[y * 16 + x / 8] << (x % 8) & 0x80 != 0)
}

fn lines(lit: impl Fn(usize, usize) -> bool) -> Vec<String> {
    let dot = |x, y| match (lit(x, y), lit(x, y + 1)) {
        (true, true) => '█',
        (true, false) => '▀',
        (false, true) => '▄',
        (false, false) => ' ',
    };
    let line = |y| (0..128).map(|x| dot(x, y)).collect();
    (0..64).step_by(2).map(line).collect()
}

fn with_screen() -> Fake {
    let mut bus = sensor(&[(0x28, 0xB8), (0x29, 0x0B), (0x2A, 100), (0x2B, 0)]);
    bus.parts.push((0x3C, [0; 256]));
    bus
}

#[test]
fn the_screen_shows_what_the_sensor_measures() {
    let mut bus = with_screen();
    let mut parts = Parts::default();
    parts.work(&mut bus, "Kitchen", 0);
    assert_eq!(parts.values(0x5F).unwrap().len(), 0);
    parts.work(&mut bus, "Kitchen", 0);
    let values = parts.values(0x5F).unwrap();
    let texts: Vec<_> = values.iter().map(Value::to_string).collect();
    assert_eq!(texts, ["20.0 °C", "55.0 %"]);
    let picture = seen(&bus);
    println!("{}", picture.join("\n"));
    assert!(picture.iter().any(|line| line.trim() != ""));

    // Whoever asks gets the same picture, in pieces of any length.
    let (shown, turn) = parts.picture().unwrap();
    let mut dots = Vec::new();
    loop {
        let mut piece = [0xFF; 300];
        match shown.dots(dots.len(), &mut piece) {
            0 => break,
            count => dots.extend_from_slice(&piece[..count]),
        }
    }
    assert_eq!(dots.len(), ssd1306::BYTES);
    assert_eq!(rows(&dots), picture);
    assert_eq!(shown.dots(usize::MAX, &mut [0; 8]), 0);

    // Nothing new, nothing sent.
    bus.written.clear();
    parts.work(&mut bus, "Kitchen", 0);
    assert_eq!(bus.written, []);
    assert_eq!(parts.picture().unwrap().1, turn);

    // Another temperature, another picture.
    bus.parts[0].1[0x2B] = 1;
    parts.work(&mut bus, "Kitchen", 0);
    assert_ne!(seen(&bus), picture);
    assert_ne!(parts.picture().unwrap().1, turn);
}

#[test]
fn a_part_that_goes_is_forgotten_and_starts_again() {
    let mut bus = with_screen();
    let mut parts = Parts::default();
    parts.work(&mut bus, "", 0);
    let gone = std::mem::take(&mut bus.parts);
    parts.work(&mut bus, "another", 0);
    assert!(!parts.works(0x5F) && !parts.works(0x3C));
    assert!(parts.picture().is_none());
    bus.parts = gone;
    bus.written.clear();
    for _ in 0..SEARCH {
        parts.work(&mut bus, "another", 0);
    }
    assert!(parts.works(0x5F) && parts.works(0x3C));
    assert!(seen(&bus).iter().any(|line| line.trim() != ""));
}

#[test]
fn long_names_and_no_values_fit() {
    for title in ["", "a name with 24 characters", "Küche"] {
        let mut bus = bus(&[(0x3C, &[])]);
        let mut parts = Parts::default();
        parts.work(&mut bus, title, 0);
        println!("{}", seen(&bus).join("\n"));
        assert!(parts.works(0x3C));
    }
}

fn values(parts: &Parts, address: u8) -> Vec<String> {
    let values = parts.values(address).unwrap();
    values
        .iter()
        .map(|it| format!("{} {it}", it.what))
        .collect()
}

#[test]
fn light_movement_and_magnetism_are_measured() {
    let mut bus = bus(&[
        // 120 counts are 100 lux.
        (0x23, &[(0, 0), (1, 120)]),
        (
            0x68,
            &[
                (0x75, 0x68),
                (0x3B, 0x40),
                (0x3D, 0xE0),
                // The temperature between them is left out.
                (0x41, 0x55),
                (0x44, 131),
                (0x47, 0xFF),
                (0x48, 0x7D),
            ],
        ),
        (
            0x0E,
            &[
                (0x07, 0xC4),
                (0x01, 0x01),
                (0x02, 0xF4),
                (0x05, 0xFF),
                (0x06, 0xF6),
            ],
        ),
    ]);
    let mut parts = Parts::default();
    parts.work(&mut bus, "", 0);
    parts.work(&mut bus, "", 0);
    assert_eq!(values(&parts, 0x23), ["light 100.0 lx"]);
    assert_eq!(
        values(&parts, 0x68),
        [
            "acceleration x 1.0 g",
            "acceleration y -0.5 g",
            "acceleration z 0.0 g",
            "rotation x 1.0 °/s",
            "rotation y 0.0 °/s",
            "rotation z -1.0 °/s",
        ]
    );
    assert_eq!(
        values(&parts, 0x0E),
        [
            "magnetism x 50.0 µT",
            "magnetism y 0.0 µT",
            "magnetism z -1.0 µT"
        ]
    );
    let sent = |address: u8| {
        let to = bus.written.iter().filter(move |(to, _)| *to == address);
        to.map(|(_, data)| data.clone()).collect::<Vec<_>>()
    };
    assert_eq!(sent(0x68), [[0x6B, 0], [0x1B, 0], [0x1C, 0]]);
    assert_eq!(sent(0x0E), [[0x10, 0], [0x11, 0x80], [0x10, 0x19]]);
}

#[test]
fn the_brightest_light_and_the_strongest_field_are_no_problem() {
    let mut bus = bus(&[
        (0x23, &[(0, 0xFF), (1, 0xFF)]),
        (0x0E, &[(0x07, 0xC4), (0x01, 0x80)]),
    ]);
    let mut parts = Parts::default();
    parts.work(&mut bus, "", 0);
    parts.work(&mut bus, "", 0);
    assert_eq!(values(&parts, 0x23), ["light 54612.5 lx"]);
    assert_eq!(values(&parts, 0x0E)[0], "magnetism x -3276.8 µT");
}

/// Calculated with the formula of Espressif in another language.
const PRESSURES: &[([u8; 20], u32, u32, i32, i32)] = &[
    (
        [
            125, 128, 111, 125, 216, 226, 193, 216, 226, 174, 104, 206, 163, 85, 3, 112, 117, 153,
            55, 187,
        ],
        8180411,
        12809176,
        919,
        71102,
    ),
    (
        [
            229, 202, 80, 122, 39, 130, 236, 53, 145, 88, 211, 139, 94, 221, 203, 64, 16, 66, 64,
            186,
        ],
        7462141,
        13555064,
        2429,
        86225,
    ),
    (
        [
            208, 215, 13, 71, 163, 104, 169, 236, 198, 76, 175, 213, 13, 236, 89, 26, 70, 140, 225,
            51,
        ],
        6698465,
        7784376,
        6498,
        40841,
    ),
    (
        [
            182, 249, 67, 87, 254, 246, 226, 98, 194, 153, 98, 162, 121, 62, 51, 94, 133, 13, 211,
            141,
        ],
        8690248,
        13920020,
        -3498,
        75050,
    ),
    (
        [
            124, 152, 167, 27, 162, 216, 78, 240, 148, 32, 181, 216, 164, 162, 164, 42, 78, 94, 9,
            174,
        ],
        7598558,
        11514888,
        4066,
        102423,
    ),
    (
        [
            150, 15, 127, 214, 66, 179, 139, 119, 56, 164, 173, 226, 57, 89, 180, 122, 130, 237,
            252, 33,
        ],
        6815409,
        12250425,
        7639,
        94701,
    ),
    (
        [
            128, 28, 219, 43, 20, 81, 75, 228, 241, 187, 33, 254, 7, 84, 39, 250, 152, 205, 92, 189,
        ],
        8323834,
        7426473,
        -214,
        51437,
    ),
    (
        [
            133, 22, 144, 161, 191, 151, 98, 59, 68, 28, 41, 38, 72, 140, 93, 130, 227, 21, 164,
            221,
        ],
        8210108,
        10761981,
        500,
        77548,
    ),
];

/// Answers with the temperature or the pressure, whichever was asked for.
fn pressure_sensor(calibration: &[u8; 20], version: u8) -> Fake {
    let mut all = vec![(0x6B, 0x42), (0xF4, version << 6)];
    all.extend((0xAA..).zip(calibration[..18].iter().copied()));
    all.extend([(0xD0, calibration[18]), (0xF1, calibration[19])]);
    bus(&[(0x6D, &all)])
}

#[test]
fn the_fbm320_calculates_like_its_manufacturer() {
    for (calibration, temperature, pressure, degrees, pascal) in PRESSURES {
        let mut bus = pressure_sensor(calibration, 1);
        let mut sensor = fbm320::Sensor::start(&mut bus);
        assert_eq!(sensor.read(&mut bus), Ok(None));
        for (asked, raw) in [(0x2E, temperature), (0xF4, pressure)] {
            assert_eq!(bus.written.last(), Some(&(0x6D, vec![0xF4, asked])));
            bus.parts[0].1[0xF6..0xF9].copy_from_slice(&raw.to_be_bytes()[1..]);
            let new = sensor.read(&mut bus).unwrap();
            assert_eq!(new.is_some(), asked == 0xF4);
            if let Some([first, second]) = new {
                assert_eq!(first.thousandths, pascal * 10);
                assert_eq!(second.thousandths, degrees * 10);
            }
        }
    }
}

#[test]
fn an_fbm320_that_calculates_in_another_way_is_not_used() {
    let mut bus = pressure_sensor(&[0; 20], 0);
    let mut sensor = fbm320::Sensor::start(&mut bus);
    assert_eq!(sensor.read(&mut bus), Err(Gone));
}

#[test]
fn an_fbm320_with_impossible_numbers_does_no_harm() {
    for calibration in [[0; 20], [0xFF; 20]] {
        for raw in [0, 0xFF] {
            let mut bus = pressure_sensor(&calibration, 1);
            let mut sensor = fbm320::Sensor::start(&mut bus);
            for _ in 0..3 {
                let _ = sensor.read(&mut bus);
                bus.parts[0].1[0xF6..0xF9].fill(raw);
            }
        }
    }
}

#[test]
fn a_sensor_that_measures_nothing_new_loses_its_old_values() {
    let mut bus = with_screen();
    let mut parts = Parts::default();
    parts.work(&mut bus, "", 0);
    parts.work(&mut bus, "", 0);
    assert_eq!(parts.values(0x5F).unwrap().len(), 2);
    let (_, registers) = bus.parts.iter_mut().find(|part| part.0 == 0x5F).unwrap();
    registers[0x27] = 0;
    for _ in 1..MAX_SILENT {
        parts.work(&mut bus, "", 0);
        assert_eq!(parts.values(0x5F).unwrap().len(), 2);
    }
    parts.work(&mut bus, "", 0);
    assert!(parts.values(0x5F).is_none_or(|values| values.is_empty()));
    // A screen never measures anything.
    assert!(parts.works(ssd1306::ADDRESS));
}

#[test]
fn a_part_that_went_away_is_still_known() {
    let mut bus = with_screen();
    let mut parts = Parts::default();
    parts.work(&mut bus, "", 100);
    let health = |parts: &Parts, address: u8| {
        let mut all = parts.health().iter();
        let one = all.find(|one| one.known.address == address)?;
        Some((one.works, one.measured, one.since, one.losses))
    };
    // The sensor runs, but has not measured yet.
    assert_eq!(health(&parts, 0x5F), None);
    assert_eq!(health(&parts, 0x3C), Some((true, None, 100, 0)));
    parts.work(&mut bus, "", 101);
    parts.work(&mut bus, "", 102);
    assert_eq!(health(&parts, 0x5F), Some((true, Some(102), 101, 0)));

    let gone = std::mem::take(&mut bus.parts);
    for now in 103..120 {
        parts.work(&mut bus, "", now);
    }
    assert_eq!(health(&parts, 0x5F), Some((false, Some(102), 103, 1)));
    assert_eq!(health(&parts, 0x3C), Some((false, None, 103, 1)));

    bus.parts = gone;
    let mut now = 120;
    while !health(&parts, 0x5F).unwrap().0 {
        assert!(now < 120 + 2 * SEARCH);
        parts.work(&mut bus, "", now);
        now += 1;
    }
    let back = now - 1;
    assert_eq!(health(&parts, 0x5F), Some((true, Some(back), back, 1)));
    assert!(health(&parts, 0x3C).unwrap().0);
}

#[test]
fn a_stuck_sensor_goes_away_once() {
    let mut bus = with_screen();
    let mut parts = Parts::default();
    parts.work(&mut bus, "", 0);
    parts.work(&mut bus, "", 1);
    let (_, registers) = bus.parts.iter_mut().find(|part| part.0 == 0x5F).unwrap();
    registers[0x27] = 0;
    for now in 2..100 {
        parts.work(&mut bus, "", now);
    }
    let sensor = parts.health().iter().find(|one| one.known.address == 0x5F);
    let sensor = sensor.unwrap();
    assert!(!sensor.works);
    assert_eq!((sensor.measured, sensor.losses), (Some(1), 1));
    assert_eq!(sensor.since, 1 + u32::from(MAX_SILENT));
}
