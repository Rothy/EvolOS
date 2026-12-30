//! What a codec says about its parts. It is only asked here, nothing changes.

use crate::controller::Talk;
use crate::registers::*;
use alloc::vec::Vec;

const ROOT: u8 = 0;
/// The kind of group that is for sound.
const FOR_SOUND: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Turns numbers into sound.
    Converter,
    Mixer,
    Selector,
    /// A socket, or speakers inside the PC.
    Pin,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widget {
    pub node: u8,
    pub kind: Kind,
    pub abilities: u32,
    /// The nodes that it can get sound from.
    pub inputs: Vec<u8>,
    pub input_volume: Volume,
    pub output_volume: Volume,
    /// What a pin can do.
    pub pin: u32,
    /// What a pin is for, from the maker of the PC.
    pub place: Place,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Volume(u32);

impl Volume {
    /// The step that changes nothing, neither louder nor quieter.
    pub fn neutral(self) -> u16 {
        let [neutral, most] = [0, 8].map(|shift| (self.0 >> shift & 0x7F) as u16);
        neutral.min(most)
    }

    pub fn can_mute(self) -> bool {
        self.0 & volume::CAN_MUTE != 0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outlet {
    Line,
    Speakers,
    Headphones,
}

impl Place {
    pub fn outlet(self) -> Option<Outlet> {
        const NOT_CONNECTED: u32 = 1;
        if self.0 >> 30 == NOT_CONNECTED {
            return None;
        }
        match self.0 >> 20 & 0xF {
            0 => Some(Outlet::Line),
            1 => Some(Outlet::Speakers),
            2 => Some(Outlet::Headphones),
            _ => None,
        }
    }

    /// The maker says that the socket cannot feel a plug.
    fn feels_nothing(self) -> bool {
        self.0 >> 8 & 1 != 0
    }
}

impl Widget {
    pub fn is_digital(&self) -> bool {
        self.abilities & widget::IS_DIGITAL != 0
    }

    /// Whether sound can leave the PC here, and how.
    pub fn outlet(&self) -> Option<Outlet> {
        let can_play = self.kind == Kind::Pin && self.pin & pin::IS_OUTPUT != 0;
        self.place
            .outlet()
            .filter(|_| can_play && !self.is_digital())
    }

    pub fn feels_plug(&self) -> bool {
        self.pin & pin::FEELS_PLUG != 0 && !self.place.feels_nothing()
    }
}

/// The part of a codec that is for sound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Codec {
    pub address: u8,
    pub maker: u32,
    pub group: u8,
    pub widgets: Vec<Widget>,
}

impl Codec {
    /// `None` if it has no part for sound, such as a modem.
    pub fn read(talk: &mut impl Talk, address: u8) -> Option<Codec> {
        let mut parameter = |node, which| talk.ask(address, node, verb::PARAMETER, which);
        let maker = parameter(ROOT, parameter::MAKER)?;
        let group = nodes(parameter(ROOT, parameter::NODES)?).find(|node| {
            parameter(*node, parameter::GROUP).is_some_and(|it| it & 0xFF == FOR_SOUND)
        })?;
        let widgets = nodes(parameter(group, parameter::NODES)?);
        let common = [parameter::INPUT_VOLUME, parameter::OUTPUT_VOLUME]
            .map(|which| Volume(parameter(group, which).unwrap_or(0)));
        let widgets = widgets.filter_map(|node| read_widget(talk, address, node, common));
        Some(Codec {
            address,
            maker,
            group,
            widgets: widgets.collect(),
        })
    }

    pub fn widget(&self, node: u8) -> Option<&Widget> {
        self.widgets.iter().find(|widget| widget.node == node)
    }
}

fn nodes(answer: u32) -> impl Iterator<Item = u8> + use<> {
    let [count, first] = [answer as u8, (answer >> 16) as u8];
    first..first.saturating_add(count)
}

fn read_widget(talk: &mut impl Talk, codec: u8, node: u8, common: [Volume; 2]) -> Option<Widget> {
    let mut parameter = |which| talk.ask(codec, node, verb::PARAMETER, which);
    let abilities = parameter(parameter::WIDGET)?;
    let kind = match abilities >> 20 & 0xF {
        0 => Kind::Converter,
        2 => Kind::Mixer,
        3 => Kind::Selector,
        4 => Kind::Pin,
        _ => Kind::Other,
    };
    let [input_volume, output_volume] = if abilities & widget::HAS_OWN_VOLUME != 0 {
        [parameter::INPUT_VOLUME, parameter::OUTPUT_VOLUME]
            .map(|which| Volume(parameter(which).unwrap_or(0)))
    } else {
        common
    };
    let (mut pin, mut place) = (0, Place::default());
    if kind == Kind::Pin {
        pin = parameter(parameter::PIN)?;
        place = Place(talk.ask(codec, node, verb::PLACE, 0)?);
    }
    let inputs = if abilities & widget::HAS_CONNECTIONS != 0 {
        read_inputs(talk, codec, node)?
    } else {
        Vec::new()
    };
    Some(Widget {
        node,
        kind,
        abilities,
        inputs,
        input_volume,
        output_volume,
        pin,
        place,
    })
}

/// The list has several nodes in each answer. A marked one means all nodes from
/// the one before it on.
fn read_inputs(talk: &mut impl Talk, codec: u8, node: u8) -> Option<Vec<u8>> {
    const LONG: u32 = 1 << 7;
    let length = talk.ask(codec, node, verb::PARAMETER, parameter::CONNECTIONS)?;
    let bits = if length & LONG != 0 { 16 } else { 8 };
    let in_one = 32 / bits;
    let mut inputs: Vec<u8> = Vec::new();
    for start in (0..length & 0x7F).step_by(in_one as usize) {
        let answer = talk.ask(codec, node, verb::CONNECTIONS, start as u8)?;
        for place in 0..in_one.min((length & 0x7F) - start) {
            let entry = answer >> (place * bits) & ((1 << bits) - 1);
            let mark = 1 << (bits - 1);
            // No codec has nodes above this.
            let input = (entry & !mark) as u8 & 0x7F;
            match inputs.last() {
                Some(&last) if entry & mark != 0 => {
                    inputs.extend(last.saturating_add(1)..=input);
                }
                _ => inputs.push(input),
            }
        }
    }
    Some(inputs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers only questions about the inputs of one node.
    struct Listed(u32, Vec<u32>);

    impl Talk for Listed {
        fn ask(&mut self, _: u8, _: u8, verb: u16, data: u8) -> Option<u32> {
            match verb {
                verb::PARAMETER => Some(self.0),
                _ => {
                    let in_one = if self.0 & 0x80 != 0 { 2 } else { 4 };
                    self.1.get(usize::from(data) / in_one).copied()
                }
            }
        }

        fn ask_long(&mut self, _: u8, _: u8, _: u8, _: u16) -> Option<u32> {
            None
        }
    }

    #[test]
    fn lists_of_inputs_can_have_ranges_and_long_entries() {
        let read = |length, answers| read_inputs(&mut Listed(length, answers), 0, 1);
        assert_eq!(read(0, vec![]), Some(vec![]));
        assert_eq!(
            read(5, vec![0x1486_020C, 0x15]),
            Some(vec![0x0C, 2, 3, 4, 5, 6, 0x14, 0x15])
        );
        assert_eq!(
            read(0x83, vec![0x8004_0002, 0x0009]),
            Some(vec![2, 3, 4, 9])
        );
        // A range that comes first or ends before it begins.
        assert_eq!(read(2, vec![0x0285]), Some(vec![5, 2]));
        assert_eq!(read(2, vec![0x8305]), Some(vec![5]));
        assert_eq!(read(5, vec![0x0403_0201]), None);
    }

    #[test]
    fn the_neutral_volume_is_never_louder_than_possible() {
        assert_eq!(Volume(0x8005_1F17).neutral(), 0x17);
        assert_eq!(Volume(0x0000_0305).neutral(), 3);
        assert!(Volume(0x8000_0000).can_mute() && !Volume(0x57).can_mute());
    }

    #[test]
    fn a_place_says_what_is_connected() {
        for (place, outlet) in [
            (0x9017_0110, Some(Outlet::Speakers)),
            (0x0321_1020, Some(Outlet::Headphones)),
            (0x0101_4010, Some(Outlet::Line)),
            (0x4111_11F0, None),
            (0x03A1_1030, None),
        ] {
            assert_eq!(Place(place).outlet(), outlet, "{place:x}");
        }
    }
}
