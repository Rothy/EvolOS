//! Finds the way of the sound through a codec, from each outlet back to a
//! converter. All converters play the same.

use crate::codec::{Codec, Kind, Outlet};
use alloc::{
    collections::{BTreeMap, VecDeque},
    vec::Vec,
};

/// One widget of a route and the input that it takes the sound from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    pub node: u8,
    /// `None` for a converter.
    pub input: Option<u8>,
}

/// Begins with the pin and ends with a converter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub outlet: Outlet,
    pub steps: Vec<Step>,
}

/// One route for each outlet that can have one.
pub fn find_routes(codec: &Codec) -> Vec<Route> {
    // Two routes can share a widget, and then also its input.
    let mut chosen = BTreeMap::new();
    let outlets = codec
        .widgets
        .iter()
        .filter_map(|widget| Some((widget.node, widget.outlet()?)));
    let routes = outlets.filter_map(|(pin, outlet)| {
        let steps = find_route(codec, pin, &chosen)?;
        chosen.extend(
            steps
                .iter()
                .filter_map(|step| Some((step.node, step.input?))),
        );
        Some(Route { outlet, steps })
    });
    routes.collect()
}

/// The shortest one, because the others lead through the mixer for microphones.
fn find_route(codec: &Codec, pin: u8, chosen: &BTreeMap<u8, u8>) -> Option<Vec<Step>> {
    // From where the search came to each node, and by which input of that.
    let mut seen: BTreeMap<u8, Option<Step>> = BTreeMap::from([(pin, None)]);
    let mut open = VecDeque::from([pin]);
    while let Some(node) = open.pop_front() {
        let Some(widget) = codec.widget(node) else {
            continue;
        };
        match widget.kind {
            Kind::Converter if !widget.is_digital() => {
                let mut steps = Vec::from([Step { node, input: None }]);
                let mut from = seen[&node];
                while let Some(step) = from {
                    steps.push(step);
                    from = seen[&step.node];
                }
                steps.reverse();
                return Some(steps);
            }
            Kind::Mixer | Kind::Selector => {}
            Kind::Pin if node == pin => {}
            _ => continue,
        }
        for (input, next) in (0..).zip(&widget.inputs) {
            let is_free = chosen.get(&node).is_none_or(|it| *it == input);
            if is_free && !seen.contains_key(next) {
                let step = Step {
                    node,
                    input: Some(input),
                };
                seen.insert(*next, Some(step));
                open.push_back(*next);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{CONVERTER, Device, HEADPHONES, LOOP, MIXER, SPEAKERS};

    fn codec() -> Codec {
        let device = Device::new();
        Codec::read(&mut Device::start(&device).unwrap(), 0).unwrap()
    }

    fn step(node: u8, input: Option<u8>) -> Step {
        Step { node, input }
    }

    #[test]
    fn each_outlet_gets_the_short_way_to_a_converter() {
        let to_converter = [step(MIXER, Some(1)), step(CONVERTER, None)];
        let speakers = Route {
            outlet: Outlet::Speakers,
            steps: [&[step(SPEAKERS, Some(0))], &to_converter[..]].concat(),
        };
        let headphones = Route {
            outlet: Outlet::Headphones,
            steps: [&[step(HEADPHONES, Some(1))], &to_converter[..]].concat(),
        };
        assert_eq!(find_routes(&codec()), [speakers, headphones]);
    }

    #[test]
    fn a_shared_widget_keeps_its_input() {
        let mut codec = codec();
        let change = |codec: &mut Codec, node, inputs| {
            let mut all = codec.widgets.iter_mut();
            all.find(|it| it.node == node).unwrap().inputs = inputs;
        };
        // Headphones reach a converter by the loop first, but the speakers have
        // already chosen another input of it.
        change(&mut codec, SPEAKERS, vec![LOOP]);
        change(&mut codec, LOOP, vec![MIXER, CONVERTER]);
        change(&mut codec, HEADPHONES, vec![LOOP]);
        let routes = find_routes(&codec);
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].steps[1..], routes[1].steps[1..]);
    }

    #[test]
    fn circles_and_missing_nodes_end_the_search() {
        let mut codec = codec();
        for widget in &mut codec.widgets {
            widget.inputs = vec![LOOP, MIXER, 0x55];
        }
        assert_eq!(find_routes(&codec), []);
    }
}
