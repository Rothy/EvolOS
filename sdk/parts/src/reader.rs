//! Reads texts, calculations and code, and knows which names they may use.

use alloc::{borrow::ToOwned, collections::BTreeSet, format, rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;
use evolos_script::{
    Expression, Statements, instead_of, is_built_in,
    json::{Json, What as Is},
};

use crate::{
    Problem,
    color::color,
    description::{Calc, Code, Each, Numbers, Paint, Piece, Text},
    json::sentence,
    things::Signature,
    tidy::{is_kind, is_property},
};

/// What EvolOS offers to programs.
pub const ABILITIES: &[&str] = &["time"];
/// More than anybody can look at.
const MOST: usize = 3_000;
const DEEPEST: usize = 24;
const MOST_PROBLEMS: usize = 12;

/// All names that the parts of a view define.
#[derive(Default)]
pub struct Names {
    pub values: Vec<String>,
    /// Functions and constants.
    pub processes: Vec<String>,
    /// Those that the view names.
    pub abilities: Vec<String>,
    pub elements: Vec<Signature>,
    /// Whether the processes could be read, so that a missing name is missing.
    pub is_whole: bool,
}

pub struct Reader<'a> {
    pub names: &'a Names,
    /// How problems call the part.
    part: String,
    /// An own element does not know the values.
    pub is_element: bool,
    problems: Vec<Problem>,
    /// What could be meant well, but does nothing.
    hints: Vec<Problem>,
    /// Entries, indexes and parameters around the current place.
    pub scope: Vec<String>,
    /// Everything it uses from other parts.
    pub uses: BTreeSet<String>,
    pub used_elements: BTreeSet<usize>,
    count: usize,
    depth: usize,
}

/// An object, and which of its names somebody asked for.
pub struct Fields<'a> {
    pub line: u32,
    entries: &'a [(String, Json)],
    known: RefCell<Vec<&'static str>>,
}

impl<'a> Fields<'a> {
    pub fn get(&self, name: &'static str) -> Option<&'a Json> {
        self.known.borrow_mut().push(name);
        let mut entries = self.entries.iter();
        let entry = entries.find(|(one, _)| one == name).map(|(_, json)| json);
        entry.filter(|json| json.what != Is::Null)
    }

    /// The first of these names that is there.
    pub fn kind(&self, kinds: &[&'static str]) -> Option<(&'static str, &'a Json)> {
        self.entries.iter().find_map(|(name, json)| {
            let kind = kinds.iter().find(|kind| *kind == name)?;
            self.known.borrow_mut().push(kind);
            Some((*kind, json))
        })
    }
}

impl<'a> Reader<'a> {
    pub fn new(names: &'a Names, part: impl Into<String>) -> Self {
        Reader {
            names,
            part: part.into(),
            is_element: false,
            problems: Vec::new(),
            hints: Vec::new(),
            scope: Vec::new(),
            uses: BTreeSet::new(),
            used_elements: BTreeSet::new(),
            count: 0,
            depth: 0,
        }
    }

    pub fn wrong(&mut self, line: u32, text: impl Into<String>) {
        if self.problems.len() < MOST_PROBLEMS {
            let line = (line > 0).then_some(line);
            self.problems.push(Problem::new(&*self.part, line, text));
        }
    }

    pub fn hint(&mut self, line: u32, text: impl Into<String>) {
        if self.hints.len() < MOST_PROBLEMS {
            let line = (line > 0).then_some(line);
            self.hints.push(Problem::new(&*self.part, line, text));
        }
    }

    /// Hints are worth an answer only if something else is wrong.
    pub fn finish(self, problems: &mut Vec<Problem>, hints: &mut Vec<Problem>) {
        problems.extend(self.problems);
        hints.extend(self.hints);
    }

    pub fn fields<'j>(&mut self, json: &'j Json) -> Option<Fields<'j>> {
        if let Is::Object(entries) = &json.what {
            return Some(Fields {
                line: json.line,
                entries,
                known: RefCell::default(),
            });
        }
        self.wrong(
            json.line,
            format!("An object is needed, not {}.", short(json)),
        );
        None
    }

    /// Looks for names that nobody asked for.
    pub fn end(&mut self, what: &str, fields: &Fields) {
        let known = fields.known.borrow();
        debug_assert!(known.iter().all(|name| is_property(name)));
        for (name, json) in fields.entries {
            if known.contains(&&**name) || json.what == Is::Null {
                continue;
            }
            let mut names = known.clone();
            names.sort_unstable();
            names.dedup();
            let names = names.join(", ");
            let text = format!("{what} does not know `{name}`. It knows: {names}.");
            let is_code = matches!(&json.what, Is::Text(text) if text.contains('('));
            let is_kind = is_kind(name) && matches!(json.what, Is::Text(_) | Is::List(_));
            if is_code || is_kind || name.starts_with("on") {
                self.wrong(json.line, text);
            } else {
                self.hint(json.line, text);
            }
        }
    }

    /// Everything inside of `json`, one after the other.
    pub fn items<T>(
        &mut self,
        json: &Json,
        mut read: impl FnMut(&mut Self, &Json) -> Option<T>,
    ) -> Vec<T> {
        let items = match &json.what {
            Is::List(items) => items.as_slice(),
            Is::Null => &[],
            _ => core::slice::from_ref(json),
        };
        if self.depth == DEEPEST {
            self.wrong(json.line, "Too many elements are inside of each other.");
            return Vec::new();
        }
        self.depth += 1;
        let mut all = Vec::with_capacity(items.len());
        for item in items {
            self.count += 1;
            if self.count == MOST {
                let text = format!("More than {MOST} elements. Use `each` to repeat something.");
                self.wrong(item.line, text);
            }
            if self.count < MOST {
                all.extend(read(self, item));
            }
        }
        self.depth -= 1;
        all
    }

    /// Reads with more names around.
    pub fn with<T>(&mut self, names: &[&str], read: impl FnOnce(&mut Self) -> T) -> T {
        let before = self.scope.len();
        self.scope.extend(names.iter().map(|&name| name.to_owned()));
        let result = read(self);
        self.scope.truncate(before);
        result
    }

    fn is_known(&self, name: &str) -> bool {
        let is_in = |names: &[String]| names.iter().any(|one| one == name);
        is_built_in(name)
            || is_in(&self.names.processes)
            || is_in(&self.names.abilities)
            || !self.is_element && is_in(&self.names.values)
    }

    pub fn check_names(&mut self, line: u32, source: &str, names: &[String]) {
        for name in names {
            if self.is_known(name) {
                self.uses.insert(name.clone());
                continue;
            }
            let text = if let Some(instead) = instead_of(name) {
                format!(
                    "There is no `{name}` in `{}`. {}",
                    cut(source),
                    sentence(instead)
                )
            } else if ABILITIES.contains(&&**name) {
                format!("`{name}` is an ability. Name it in the part `=== abilities`: [\"{name}\"]")
            } else if self.is_element && self.names.values.contains(name) {
                format!(
                    "An element knows only its parameters. Add `{name}` to \"takes\", and give \
                     it with \"with\"."
                )
            } else if self.names.is_whole {
                format!("Nothing has the name `{name}` in `{}`.", cut(source))
            } else {
                continue;
            };
            self.wrong(line, text);
        }
    }

    /// Tells the current item from all others.
    pub fn number(&self) -> u16 {
        self.count as u16
    }

    /// Tries to read a calculation without a word about it.
    fn try_calc(&self, source: &str) -> Option<Expression> {
        Expression::read(source, &self.locals()).ok()
    }

    /// Whether it is a calculation with the innermost name.
    pub fn speaks_of_entry(&self, source: &str) -> bool {
        Expression::read(source, &[]).is_ok_and(|expression| {
            let names = expression.names();
            let is_there = |name: &String| self.scope.contains(name) || self.is_known(name);
            names.iter().any(|name| self.scope.last() == Some(name)) && names.iter().all(is_there)
        })
    }

    fn locals(&self) -> Vec<&str> {
        self.scope.iter().map(|name| &**name).collect()
    }

    fn expression(&mut self, line: u32, source: &str) -> Option<Rc<Code<Expression>>> {
        match Expression::read(source, &self.locals()) {
            Ok(expression) => {
                self.check_names(line, source, expression.names());
                Some(code(line, source, expression))
            }
            Err(problem) => {
                let text = format!("In `{}`: {}", cut(source), sentence(&problem.text));
                self.wrong(line, text);
                None
            }
        }
    }

    pub fn code(&mut self, json: &Json) -> Option<Rc<Code<Statements>>> {
        let Is::Text(source) = &json.what else {
            self.wrong(json.line, format!("Code is needed, not {}.", short(json)));
            return None;
        };
        match Statements::read(source, &self.locals()) {
            Ok(statements) => {
                self.check_names(json.line, source, statements.names());
                Some(code(json.line, source, statements))
            }
            Err(problem) => {
                let text = format!("In `{}`: {}", cut(source), sentence(&problem.text));
                self.wrong(json.line, text);
                None
            }
        }
    }

    pub fn maybe_code(&mut self, json: Option<&Json>) -> Option<Rc<Code<Statements>>> {
        json.and_then(|json| self.code(json))
    }

    /// A calculation of a number, a list or whether something is true. An
    /// object makes no sense there, so braces around it are like in a text.
    pub fn calc(&mut self, json: &Json) -> Option<Calc> {
        Some(match &json.what {
            Is::Null => Calc::Nothing,
            Is::Flag(flag) => Calc::Flag(*flag),
            Is::Number(number) => Calc::Number(*number),
            Is::Text(source) => {
                Calc::Run(self.expression(json.line, without_braces(source).unwrap_or(source))?)
            }
            Is::List(items) => Calc::List(
                items
                    .iter()
                    .map(|item| self.calc(item))
                    .collect::<Option<_>>()?,
            ),
            Is::Object(_) => return self.any(json),
        })
    }

    pub fn maybe_calc(&mut self, json: Option<&Json>) -> Option<Calc> {
        json.and_then(|json| self.calc(json))
    }

    /// A calculation of any value, such as what is dragged.
    pub fn any(&mut self, json: &Json) -> Option<Calc> {
        Some(match &json.what {
            Is::Text(source) => Calc::Run(self.expression(json.line, source)?),
            Is::List(items) => Calc::List(
                items
                    .iter()
                    .map(|item| self.any(item))
                    .collect::<Option<_>>()?,
            ),
            Is::Object(entries) => {
                let entries = entries.iter();
                let entries = entries.map(|(name, json)| Some((name.clone(), self.any(json)?)));
                Calc::Object(entries.collect::<Option<_>>()?)
            }
            _ => return self.calc(json),
        })
    }

    /// The value of a parameter. Here models also write plain texts, colors
    /// and texts with braces.
    pub fn parameter(&mut self, json: &Json) -> Option<Calc> {
        let Is::Text(source) = &json.what else {
            return self.any(json);
        };
        let plain = || Calc::Text(Text([Piece::Plain(source.clone())].into()));
        let mut parts = source.split('-');
        let is_joined = source.contains('-') && parts.all(|part| is_word(part) || is_digits(part));
        let inner = without_braces(source).filter(|inner| is_word(inner));
        if let Some(expression) = self.try_calc(inner.unwrap_or(source)) {
            let mut names = expression.names().iter();
            // `stock-top` is a name, unless both are there.
            if names.any(|name| !self.is_known(name)) && (is_joined || color(source).is_some()) {
                return Some(plain());
            }
            self.check_names(json.line, source, expression.names());
            return Some(Calc::Run(code(json.line, source, expression)));
        }
        if color(source).is_some() || source.is_empty() {
            return Some(plain());
        }
        if source.contains('{') {
            return Some(Calc::Text(self.text(json)));
        }
        if source.contains(['(', '[', '=', '?', '\'', '"', '`']) {
            self.expression(json.line, source)?;
        }
        Some(plain())
    }

    /// A text with calculations in braces.
    pub fn text(&mut self, json: &Json) -> Text {
        let text = match &json.what {
            Is::Text(text) => text,
            Is::Null => return Text::default(),
            Is::Number(_) | Is::Flag(_) => {
                return Text([Piece::Plain(json.write(false))].into());
            }
            Is::List(_) | Is::Object(_) => {
                self.wrong(json.line, format!("A text is needed, not {}.", short(json)));
                return Text::default();
            }
        };
        self.text_in(json.line, text)
    }

    pub fn text_in(&mut self, line: u32, text: &str) -> Text {
        let mut pieces = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            if start > 0 {
                pieces.push(Piece::Plain(rest[..start].into()));
            }
            rest = &rest[start + 1..];
            let end = end_of_braces(rest).or_else(|| {
                let is_whole = self.try_calc(rest.trim()).is_some();
                is_whole.then_some(rest.len())
            });
            let Some(end) = end else {
                self.wrong(line, format!("A `}}` is missing in `{}`.", cut(text)));
                return Text(pieces);
            };
            let source = rest[..end].trim();
            if source.is_empty() {
                pieces.push(Piece::Plain("{}".into()));
            } else {
                pieces.extend(self.expression(line, source).map(Piece::Run));
            }
            rest = rest.get(end + 1..).unwrap_or("");
        }
        if !rest.is_empty() {
            pieces.push(Piece::Plain(rest.into()));
        }
        Text(pieces)
    }

    pub fn maybe_text(&mut self, json: Option<&Json>) -> Text {
        json.map_or_else(Text::default, |json| self.text(json))
    }

    /// One of a few words, or a text that gives one of them.
    pub fn word(&mut self, json: Option<&Json>, words: &[&str]) -> Text {
        let text = self.maybe_text(json);
        if let [Piece::Plain(word)] = text.0.as_slice()
            && !words.contains(&&**word)
        {
            let line = json.map_or(0, |json| json.line);
            self.hint(line, format!("`{word}` is none of: {}.", words.join(", ")));
        }
        text
    }

    /// A color, a text with one, or a calculation of one without braces.
    pub fn paint(&mut self, json: Option<&Json>) -> Option<Paint> {
        let json = json?;
        let source = match &json.what {
            Is::Text(source) => source,
            Is::Flag(false) => return None,
            _ => {
                self.wrong(
                    json.line,
                    format!("A color is needed, not {}.", short(json)),
                );
                return None;
            }
        };
        let is_local = self.scope.iter().any(|name| name == source.trim());
        if let Some(color) = color(source).filter(|_| !is_local) {
            return Some(Paint::Color(color));
        }
        if source.contains('{') {
            return Some(Paint::Calc(Calc::Text(self.text(json))));
        }
        match self.try_calc(source) {
            Some(expression) if expression.names().iter().all(|name| self.is_known(name)) => {
                self.check_names(json.line, source, expression.names());
                Some(Paint::Calc(Calc::Run(code(json.line, source, expression))))
            }
            _ => {
                let source = cut(source);
                let text = format!(
                    "`{source}` is no color. Use \"#1a5fb4\", \"crimson\" or \"{{calculation}}\"."
                );
                self.wrong(json.line, text);
                None
            }
        }
    }

    /// `count` numbers, or a calculation of a list of them.
    pub fn numbers(&mut self, json: &Json, count: usize, names: &str) -> Option<Numbers> {
        match &json.what {
            Is::List(items) => {
                if items.len() < count {
                    self.wrong(json.line, format!("{} needs [{names}].", short(json)));
                    return None;
                }
                let items = items.iter().map(|item| self.calc(item));
                Some(Numbers::Each(items.collect::<Option<_>>()?))
            }
            Is::Text(_) => self.calc(json).map(Numbers::List),
            _ => {
                self.wrong(
                    json.line,
                    format!("[{names}] is needed, not {}.", short(json)),
                );
                None
            }
        }
    }

    pub fn place(&mut self, json: &Json) -> Option<Rc<Code<Expression>>> {
        let Is::Text(source) = &json.what else {
            let text = format!("The name of a value is needed, not {}.", short(json));
            self.wrong(json.line, text);
            return None;
        };
        let source = without_braces(source).unwrap_or(source);
        let expression = self.expression(json.line, source)?;
        if !expression.run.is_place() {
            let source = cut(source);
            let text = format!("`{source}` cannot be changed. Use a value such as task.done.");
            self.wrong(json.line, text);
            return None;
        }
        Some(expression)
    }

    /// The name of an entry or an index.
    fn name<'j>(&mut self, json: Option<&'j Json>) -> Option<&'j str> {
        let json = json?;
        match &json.what {
            Is::Text(name) if is_word(name) => Some(name),
            _ => {
                self.wrong(json.line, format!("{} is no name.", short(json)));
                None
            }
        }
    }

    /// Reads a repetition, and then its content with the names of the entry.
    /// The condition moves in if it speaks of the entry.
    pub fn each<T>(
        &mut self,
        list: &Json,
        fields: &Fields,
        content: impl FnOnce(&mut Self) -> T,
    ) -> Option<(Each, Option<Calc>, T)> {
        let entry = self.name(fields.get("as")).unwrap_or("item");
        let index = self.name(fields.get("index"));
        let names: Vec<&str> = [Some(entry), index].into_iter().flatten().collect();
        let list = self.calc(list);
        let condition = fields.get("if");
        let is_filter = condition.is_some_and(|json| match &json.what {
            Is::Text(source) => {
                let source = without_braces(source).unwrap_or(source);
                let expression = self.try_calc(source);
                expression.is_some_and(|expression| {
                    let mut used = expression.names().iter();
                    used.any(|name| names.contains(&&**name) && !self.is_known(name))
                })
            }
            _ => false,
        });
        let outer = condition.filter(|_| !is_filter);
        let outer = self.maybe_calc(outer);
        let (filter, content) = self.with(&names, |reader| {
            let filter = reader.maybe_calc(condition.filter(|_| is_filter));
            (filter, content(reader))
        });
        let each = Each {
            list: list?,
            has_index: index.is_some(),
            filter,
        };
        Some((each, outer, content))
    }
}

fn code<T>(line: u32, source: &str, run: T) -> Rc<Code<T>> {
    let source = source.into();
    Rc::new(Code { line, source, run })
}

/// How a problem shows a piece of JSON.
pub fn short(json: &Json) -> String {
    format!("`{}`", cut(&json.write(false)))
}

pub fn cut(text: &str) -> String {
    const LONGEST: usize = 70;
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|letter| letter.is_ascii_digit())
}

pub fn is_word(text: &str) -> bool {
    let mut letters = text.chars();
    let begins = |letter: char| letter.is_alphabetic() || matches!(letter, '_' | '$');
    letters.next().is_some_and(begins)
        && letters.all(|letter| letter.is_alphanumeric() || matches!(letter, '_' | '$'))
}

/// What is inside, if braces are around everything.
fn without_braces(text: &str) -> Option<&str> {
    let inner = text.trim().strip_prefix('{')?;
    let end = end_of_braces(inner)?;
    (end + 1 == inner.len()).then(|| inner[..end].trim())
}

/// Where the braces end that began before `text`.
fn end_of_braces(text: &str) -> Option<usize> {
    let (mut depth, mut quote) = (0, None);
    let mut letters = text.char_indices();
    while let Some((place, letter)) = letters.next() {
        match (quote, letter) {
            (Some(_), '\\') => {
                letters.next();
            }
            (Some(open), _) => {
                if letter == open {
                    quote = None;
                }
            }
            (None, '"' | '\'' | '`') => quote = Some(letter),
            (None, '{') => depth += 1,
            (None, '}') if depth == 0 => return Some(place),
            (None, '}') => depth -= 1,
            _ => {}
        }
    }
    None
}
