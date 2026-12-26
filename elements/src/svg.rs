//! Reads the data of an SVG path, such as `M 0 0 L 10 0 Z`.

use alloc::{format, string::String, vec::Vec};
use core::f32::consts::{FRAC_PI_2, PI};
use libm::{acosf, ceilf, cosf, fabsf, hypotf, sinf, sqrtf, tanf};

use crate::outline::{Point, Step};

const MOST_STEPS: usize = 10_000;

pub fn read(data: &str) -> Result<Vec<Step>, String> {
    let mut reader = Reader { data, place: 0 };
    let mut path = Path::default();
    let mut command = None;
    while let Some(next) = reader.peek() {
        if next.is_ascii_alphabetic() {
            reader.place += 1;
            command = Some(next);
        } else {
            // Numbers without a letter repeat the command before them.
            command = match command {
                Some('M') => Some('L'),
                Some('m') => Some('l'),
                Some('Z' | 'z') | None => {
                    return Err(format!(
                        "A path needs a letter before \"{}\"",
                        reader.rest()
                    ));
                }
                other => other,
            };
        }
        path.follow(command.unwrap_or('M'), &mut reader)?;
        if path.steps.len() > MOST_STEPS {
            return Err(format!("A path can have at most {MOST_STEPS} steps"));
        }
    }
    Ok(path.steps)
}

struct Reader<'a> {
    data: &'a str,
    place: usize,
}

impl Reader<'_> {
    fn peek(&mut self) -> Option<char> {
        let left = self.data[self.place..].trim_start_matches([' ', ',', '\t', '\n', '\r']);
        self.place = self.data.len() - left.len();
        left.chars().next()
    }

    /// Enough of what follows to find it again.
    fn rest(&self) -> String {
        self.data[self.place..].chars().take(12).collect()
    }

    fn number(&mut self, command: char) -> Result<f32, String> {
        self.peek();
        let left = &self.data.as_bytes()[self.place..];
        let digits = |from: usize| {
            let digits = left[from.min(left.len())..].iter();
            from + digits.take_while(|byte| byte.is_ascii_digit()).count()
        };
        let sign = usize::from(matches!(left.first(), Some(b'+' | b'-')));
        let mut end = digits(sign);
        if left.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if matches!(left.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(left.get(end + 1), Some(b'+' | b'-')));
            let after = digits(end + 1 + sign);
            if after > end + 1 + sign {
                end = after;
            }
        }
        let number = self.data[self.place..self.place + end].parse();
        let number = number.map_err(|_| match self.rest() {
            rest if rest.is_empty() => format!("The path ends in the middle of \"{command}\""),
            rest => format!("\"{command}\" in a path needs a number instead of \"{rest}\""),
        })?;
        self.place += end;
        Ok(number)
    }

    /// Can stand directly before the next number.
    fn flag(&mut self, command: char) -> Result<bool, String> {
        match self.peek() {
            Some(flag @ ('0' | '1')) => {
                self.place += 1;
                Ok(flag == '1')
            }
            _ => Err(format!(
                "\"{command}\" in a path needs 0 or 1 instead of \"{}\"",
                self.rest()
            )),
        }
    }
}

#[derive(Default)]
struct Path {
    steps: Vec<Step>,
    start: Point,
    here: Point,
    /// The last point that pulled at a curve, and whether there were two.
    pull: Option<(Point, bool)>,
}

impl Path {
    fn follow(&mut self, command: char, reader: &mut Reader) -> Result<(), String> {
        let origin = if command.is_ascii_lowercase() {
            self.here
        } else {
            (0.0, 0.0)
        };
        let mut number = || reader.number(command);
        let mut point = || Ok::<Point, String>((origin.0 + number()?, origin.1 + number()?));
        let here = self.here;
        let pull = self.pull.take();
        let mirrored = |is_double: bool| match pull {
            Some((pull, double)) if double == is_double => {
                (2.0 * here.0 - pull.0, 2.0 * here.1 - pull.1)
            }
            _ => here,
        };
        if self.steps.is_empty() && !matches!(command, 'M' | 'm') {
            self.steps.push(Step::Move(here));
        }
        match command.to_ascii_uppercase() {
            'M' => {
                let to = point()?;
                self.steps.push(Step::Move(to));
                (self.start, self.here) = (to, to);
            }
            'L' => {
                let to = point()?;
                self.line(to);
            }
            'H' => {
                let x = origin.0 + number()?;
                self.line((x, here.1));
            }
            'V' => {
                let y = origin.1 + number()?;
                self.line((here.0, y));
            }
            'C' => {
                let (a, b, to) = (point()?, point()?, point()?);
                self.curve(a, b, to);
                self.pull = Some((b, true));
            }
            'S' => {
                let (a, b, to) = (mirrored(true), point()?, point()?);
                self.curve(a, b, to);
                self.pull = Some((b, true));
            }
            'Q' => {
                let (pull, to) = (point()?, point()?);
                self.bend(pull, to);
            }
            'T' => {
                let (pull, to) = (mirrored(false), point()?);
                self.bend(pull, to);
            }
            'A' => {
                let radii = (number()?, number()?);
                let turned = number()? * PI / 180.0;
                let (large, forward) = (reader.flag(command)?, reader.flag(command)?);
                let to = (
                    origin.0 + reader.number(command)?,
                    origin.1 + reader.number(command)?,
                );
                self.arc(radii, turned, large, forward, to);
            }
            'Z' => {
                self.steps.push(Step::Close);
                self.here = self.start;
            }
            _ => return Err(format!("A path does not know the letter \"{command}\"")),
        }
        Ok(())
    }

    fn line(&mut self, to: Point) {
        self.steps.push(Step::Line(to));
        self.here = to;
    }

    fn curve(&mut self, a: Point, b: Point, to: Point) {
        self.steps.push(Step::Curve(a, b, to));
        self.here = to;
    }

    /// A curve with only one point that pulls.
    fn bend(&mut self, pull: Point, to: Point) {
        let towards = |from: Point| {
            (
                from.0 + (pull.0 - from.0) * 2.0 / 3.0,
                from.1 + (pull.1 - from.1) * 2.0 / 3.0,
            )
        };
        self.curve(towards(self.here), towards(to), to);
        self.pull = Some((pull, false));
    }

    /// Part of an ellipse, as the SVG standard describes it in appendix B.2.
    fn arc(&mut self, radii: Point, turned: f32, large: bool, forward: bool, to: Point) {
        let from = self.here;
        let (mut across, mut down) = (fabsf(radii.0), fabsf(radii.1));
        let is_line = across < 1e-3 || down < 1e-3 || !(across + down + turned).is_finite();
        if from == to {
            return;
        }
        if is_line {
            return self.line(to);
        }
        let (sin, cos) = (sinf(turned), cosf(turned));
        let half = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
        let x = cos * half.0 + sin * half.1;
        let y = cos * half.1 - sin * half.0;
        let reach = hypotf(x / across, y / down);
        if reach > 1.0 {
            (across, down) = (across * reach, down * reach);
        }
        let squares = (across * y) * (across * y) + (down * x) * (down * x);
        let area = (across * down) * (across * down);
        let mut away = sqrtf(((area - squares) / squares).max(0.0));
        if large == forward {
            away = -away;
        }
        let inner = (away * across * y / down, -away * down * x / across);
        let center = (
            cos * inner.0 - sin * inner.1 + (from.0 + to.0) / 2.0,
            sin * inner.0 + cos * inner.1 + (from.1 + to.1) / 2.0,
        );
        let begin = angle(((x - inner.0) / across, (y - inner.1) / down));
        let end = angle(((-x - inner.0) / across, (-y - inner.1) / down));
        let mut sweep = end - begin;
        if forward && sweep < 0.0 {
            sweep += 2.0 * PI;
        } else if !forward && sweep > 0.0 {
            sweep -= 2.0 * PI;
        }
        let count = ceilf(fabsf(sweep) / FRAC_PI_2 - 1e-3).clamp(1.0, 4.0);
        let part = sweep / count;
        let pull = 4.0 / 3.0 * tanf(part / 4.0);
        let place = |angle: f32, pull: f32| {
            let x = across * (cosf(angle) - pull * sinf(angle));
            let y = down * (sinf(angle) + pull * cosf(angle));
            (center.0 + cos * x - sin * y, center.1 + sin * x + cos * y)
        };
        for index in 0..count as i32 {
            let one = begin + part * index as f32;
            let two = one + part;
            let is_last = index + 1 == count as i32;
            let next = if is_last { to } else { place(two, 0.0) };
            self.curve(place(one, pull), place(two, -pull), next);
        }
    }
}

fn angle((x, y): Point) -> f32 {
    let length = hypotf(x, y).max(1e-9);
    let angle = acosf((x / length).clamp(-1.0, 1.0));
    if y < 0.0 { -angle } else { angle }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::Outline;

    fn ends(data: &str) -> Vec<Point> {
        let steps = read(data).unwrap().into_iter();
        steps
            .filter_map(|step| match step {
                Step::Move(to) | Step::Line(to) | Step::Curve(_, _, to) => Some(to),
                Step::Close => None,
            })
            .collect()
    }

    #[test]
    fn every_command_ends_where_it_should() {
        let square = [(1.0, 1.0), (5.0, 1.0), (5.0, 5.0), (1.0, 5.0)];
        assert_eq!(ends("M 1 1 L 5 1 L 5 5 L 1 5 Z"), square);
        assert_eq!(ends("M1,1H5V5H1z"), square);
        assert_eq!(ends("m1 1h4v4h-4z"), square);
        assert_eq!(ends("M1 1 5 1 5 5 1 5"), square);
        assert_eq!(ends("m1 1 4 0 0 4-4 0"), square);
        assert_eq!(
            ends("M0 0C1 2 3 4 5 6s1 1 2 2"),
            [(0.0, 0.0), (5.0, 6.0), (7.0, 8.0)]
        );
        assert_eq!(
            ends("M0 0Q1 2 3 4T5 6t1 1"),
            [(0.0, 0.0), (3.0, 4.0), (5.0, 6.0), (6.0, 7.0)]
        );
        // After closing, the next part begins at the same place.
        assert_eq!(ends("m1 1h4z l2 2"), [(1.0, 1.0), (5.0, 1.0), (3.0, 3.0)]);
    }

    #[test]
    fn numbers_can_stand_close_together() {
        assert_eq!(ends("M.5.5-1.5-2e1"), [(0.5, 0.5), (-1.5, -20.0)]);
        assert_eq!(ends("M+1,,2"), [(1.0, 2.0)]);
        assert_eq!(ends("M0 0a5 5 0 0110 0"), ends("M 0 0 a 5 5 0 0 1 10 0"));
    }

    #[test]
    fn four_arcs_are_a_circle() {
        let data = "M 0 10 A 10 10 0 0 1 20 10 A 10 10 0 1 1 0 10 Z";
        let drawn = Outline::path(data).unwrap();
        let circle = Outline::circle((10.0, 10.0), 10.0);
        for step in 0..400 {
            let place = (
                step as f32 * 0.61 % 24.0 - 2.0,
                step as f32 * 0.37 % 24.0 - 2.0,
            );
            let away = fabsf(hypotf(place.0 - 10.0, place.1 - 10.0) - 10.0);
            if away > 0.1 {
                assert_eq!(drawn.contains(place), circle.contains(place), "{place:?}");
            }
        }
        // Too small radii grow, and without a radius it is a line.
        assert_eq!(ends("M0 0A1 1 0 0 0 20 0").last(), Some(&(20.0, 0.0)));
        assert_eq!(
            read("M0 0A0 9 0 0 0 20 0").unwrap()[1],
            Step::Line((20.0, 0.0))
        );
    }

    #[test]
    fn mistakes_are_named() {
        for (data, part) in [
            ("M 0 0 X 5", "\"X\""),
            ("M 0", "ends in the middle"),
            ("M 0 0 L 5 Z", "instead of \"Z\""),
            ("M 0 0 A 5 5 0 2 0 9 9", "0 or 1"),
            ("M 0 0 Z 5 5", "a letter before \"5 5\""),
            ("5 5", "a letter"),
            ("M 0 0 L ä", "instead of \"ä\""),
        ] {
            let error = read(data).unwrap_err();
            assert!(error.contains(part), "{data}: {error}");
        }
        assert!(read(&"L1 1".repeat(MOST_STEPS + 1)).is_err());
    }

    #[test]
    fn a_path_may_begin_without_a_place() {
        assert_eq!(ends("L 5 5"), [(0.0, 0.0), (5.0, 5.0)]);
        assert_eq!(read("  "), Ok(Vec::new()));
    }

    #[test]
    fn no_text_causes_a_crash() {
        let letters: Vec<char> = "MmLlHhVvCcSsQqTtAaZz0123456789.-+eE ,ä\u{1F600}"
            .chars()
            .collect();
        let mut seed = 7_u32;
        for _ in 0..20_000 {
            let data: String = (0..20)
                .map(|_| {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    letters[(seed >> 16) as usize % letters.len()]
                })
                .collect();
            if let Ok(outline) = Outline::path(&data) {
                outline.pieces(true, |from, to| {
                    assert!((from.0 + from.1 + to.0 + to.1).is_finite(), "{data}");
                });
            }
        }
    }
}
