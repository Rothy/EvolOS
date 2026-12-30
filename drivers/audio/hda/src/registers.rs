//! Registers of the controller and commands for the codecs, see `SOURCES.md`.

/// 16 bits: how many streams there are.
pub const GCAP: usize = 0x00;
/// 8 bits.
pub const VMAJ: usize = 0x03;
pub const GCTL: usize = 0x08;
/// 16 bits.
pub const WAKEEN: usize = 0x0C;
/// 16 bits: which codecs are there.
pub const STATESTS: usize = 0x0E;
pub const INTCTL: usize = 0x20;

pub const CORBLBASE: usize = 0x40;
pub const CORBUBASE: usize = 0x44;
/// 16 bits.
pub const CORBWP: usize = 0x48;
/// 16 bits.
pub const CORBRP: usize = 0x4A;
/// 8 bits.
pub const CORBCTL: usize = 0x4C;
/// 8 bits.
pub const CORBSIZE: usize = 0x4E;

pub const RIRBLBASE: usize = 0x50;
pub const RIRBUBASE: usize = 0x54;
/// 16 bits.
pub const RIRBWP: usize = 0x58;
/// 16 bits.
pub const RINTCNT: usize = 0x5A;
/// 8 bits.
pub const RIRBCTL: usize = 0x5C;
/// 8 bits.
pub const RIRBSTS: usize = 0x5D;
/// 8 bits.
pub const RIRBSIZE: usize = 0x5E;

pub const DPIBLBASE: usize = 0x70;
pub const DPIBUBASE: usize = 0x74;

/// The first stream. Each has [`STREAM`] bytes: inputs, outputs, then others.
pub const STREAMS: usize = 0x80;
pub const STREAM: usize = 0x20;

pub mod gctl {
    /// The controller works. Without it, everything is reset.
    pub const RUNS: u32 = 1;
}

pub mod ring {
    /// For both rings: the controller reads or writes it.
    pub const RUN: u8 = 1 << 1;
    /// The controller notes each answer in [`super::RIRBSTS`].
    pub const NOTES_ANSWERS: u8 = 1;
    /// Clears both notes, about an answer and about lost ones.
    pub const CLEAR: u8 = 1 | 1 << 2;
    /// In [`super::CORBRP`] and [`super::RIRBWP`]: begin with the first entry.
    pub const RESET: u16 = 1 << 15;
}

/// Offsets inside of a stream.
pub mod stream {
    /// 8 bits.
    pub const CONTROL: usize = 0x00;
    /// 8 bits: the number that the codecs listen to, in the upper four.
    pub const NUMBER: usize = 0x02;
    /// 8 bits.
    pub const STATUS: usize = 0x03;
    /// Where the device reads now, in bytes.
    pub const POSITION: usize = 0x04;
    pub const BYTES: usize = 0x08;
    /// 16 bits: the last entry of the list.
    pub const LAST: usize = 0x0C;
    /// 16 bits.
    pub const FORMAT: usize = 0x12;
    pub const LIST_LOW: usize = 0x18;
    pub const LIST_HIGH: usize = 0x1C;

    pub const RESET: u8 = 1;
    pub const RUN: u8 = 1 << 1;
    /// Clears all notes.
    pub const CLEAR: u8 = 1 << 2 | 1 << 3 | 1 << 4;
}

/// 48,000 times per second 16 bits for each of two sides, for the stream and
/// for the codec.
pub const FORMAT: u16 = 1 << 4 | 1;

/// Commands with 8 bits of data.
pub mod verb {
    pub const PARAMETER: u16 = 0xF00;
    pub const CONNECTIONS: u16 = 0xF02;
    pub const SENSE: u16 = 0xF09;
    pub const AMPLIFIER_SWITCH: u16 = 0xF0C;
    pub const PLACE: u16 = 0xF1C;
    pub const SELECT: u16 = 0x701;
    pub const POWER: u16 = 0x705;
    pub const LISTEN: u16 = 0x706;
    pub const PIN: u16 = 0x707;
    pub const SET_AMPLIFIER_SWITCH: u16 = 0x70C;
}

/// Commands with 16 bits of data.
pub mod long_verb {
    pub const FORMAT: u8 = 0x2;
    pub const VOLUME: u8 = 0x3;
}

/// For [`verb::PARAMETER`].
pub mod parameter {
    pub const MAKER: u8 = 0x00;
    pub const NODES: u8 = 0x04;
    pub const GROUP: u8 = 0x05;
    pub const WIDGET: u8 = 0x09;
    pub const PIN: u8 = 0x0C;
    pub const INPUT_VOLUME: u8 = 0x0D;
    pub const CONNECTIONS: u8 = 0x0E;
    pub const OUTPUT_VOLUME: u8 = 0x12;
}

pub mod widget {
    pub const HAS_INPUT_VOLUME: u32 = 1 << 1;
    pub const HAS_OUTPUT_VOLUME: u32 = 1 << 2;
    /// Its volume differs from what the group says.
    pub const HAS_OWN_VOLUME: u32 = 1 << 3;
    pub const HAS_CONNECTIONS: u32 = 1 << 8;
    pub const IS_DIGITAL: u32 = 1 << 9;
    pub const HAS_POWER: u32 = 1 << 10;
}

pub mod pin {
    pub const FEELS_PLUG: u32 = 1 << 2;
    pub const DRIVES_HEADPHONES: u32 = 1 << 3;
    pub const IS_OUTPUT: u32 = 1 << 4;
    pub const HAS_AMPLIFIER_SWITCH: u32 = 1 << 16;

    /// For [`super::verb::PIN`].
    pub const OUTPUT: u8 = 1 << 6;
    pub const HEADPHONES: u8 = 1 << 7;
    /// For [`super::verb::SET_AMPLIFIER_SWITCH`].
    pub const AMPLIFIER_ON: u8 = 1 << 1;
    /// In the answer to [`super::verb::SENSE`].
    pub const IS_PLUGGED: u32 = 1 << 31;
}

pub mod volume {
    /// What a volume can do.
    pub const CAN_MUTE: u32 = 1 << 31;

    /// For [`super::long_verb::VOLUME`].
    pub const OUTPUT: u16 = 1 << 15;
    pub const INPUT: u16 = 1 << 14;
    pub const BOTH_SIDES: u16 = 1 << 13 | 1 << 12;
    pub const MUTE: u16 = 1 << 7;
}
