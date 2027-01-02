// `re`: a small backtracking matcher with Python's rules
use super::*;

#[derive(Clone, Debug)]
enum Node {
    Char(char),
    Any,
    Set(Vec<Item>, bool),
    Start,
    End,
    TextStart,
    TextEnd,
    Word(bool),
    Group(Box<Node>, Option<usize>),
    Seq(Vec<Node>),
    Or(Vec<Node>),
    Repeat(Box<Node>, usize, usize, bool),
    Look(Box<Node>, bool),
    /// What is before this place, and how many characters that is
    Behind(Box<Node>, usize, bool),
    Back(usize),
}

#[derive(Clone, Debug)]
enum Item {
    Range(char, char),
    Class(char),
}

/// A pattern made of bytes knows only the ASCII digits, letters and spaces
fn in_class(class: char, c: char, ascii: bool) -> bool {
    match class {
        'd' if ascii => c.is_ascii_digit(),
        'w' if ascii => c.is_ascii_alphanumeric() || c == '_',
        's' if ascii => c == ' ' || ('\t'..='\r').contains(&c),
        'd' => c.is_numeric() && !c.is_alphabetic(),
        'w' => c.is_alphanumeric() || c == '_',
        's' => c.is_whitespace(),
        _ => !in_class(class.to_ascii_lowercase(), c, ascii),
    }
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    names: Vec<Option<String>>,
    /// The groups not yet closed
    open: Vec<usize>,
}

/// Marks an error for something Python's `re` has and this matcher does not
const LACKING: &str = "Unsupported";

impl Parser {
    fn fail<T>(&self, what: &str) -> Res<T> {
        Err(Exc::new("re.error", &format!("{what} at position {}", self.at)))
    }
    fn lacks<T>(&self, what: &str) -> Res<T> {
        Err(Exc::new(LACKING, what))
    }
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }
    fn eat(&mut self, text: &str) -> bool {
        let hit = self.chars[self.at..].starts_with(&text.chars().collect::<Vec<char>>());
        self.at += if hit { text.chars().count() } else { 0 };
        hit
    }
    fn either(&mut self) -> Res<Node> {
        let mut options = vec![self.sequence()?];
        while self.eat("|") {
            options.push(self.sequence()?);
        }
        Ok(if options.len() == 1 { options.remove(0) } else { Node::Or(options) })
    }
    fn sequence(&mut self) -> Res<Node> {
        let mut parts = Vec::new();
        while self.peek().is_some_and(|c| c != '|' && c != ')') {
            let atom = self.atom()?;
            parts.push(self.repeat(atom)?);
        }
        Ok(Node::Seq(parts))
    }
    fn repeat(&mut self, mut atom: Node) -> Res<Node> {
        let mut repeated = false;
        loop {
            let start = self.at;
            let (low, high) = match self.peek() {
                Some('*') => (0, usize::MAX),
                Some('+') if repeated => return self.lacks("possessive repeats in a pattern"),
                Some('+') => (1, usize::MAX),
                Some('?') => (0, 1),
                Some('{') => match self.counts() {
                    Some(counts) => counts,
                    None => return Ok(atom),
                },
                _ => return Ok(atom),
            };
            if repeated {
                self.at = start;
                return self.fail("multiple repeat");
            }
            if matches!(atom, Node::Start | Node::End | Node::TextStart | Node::TextEnd | Node::Word(_)) {
                self.at = start;
                return self.fail("nothing to repeat");
            }
            self.at += 1;
            let greedy = !self.eat("?");
            atom = Node::Repeat(Box::new(atom), low, high, greedy);
            repeated = true;
        }
    }
    /// `{m}`, `{m,}` or `{m,n}`; leaves the position on the closing brace
    fn counts(&mut self) -> Option<(usize, usize)> {
        let end = self.at + self.chars[self.at..].iter().position(|c| *c == '}')?;
        let text: String = self.chars[self.at + 1..end].iter().collect();
        let counts = match text.split_once(',') {
            None => text.parse().ok().map(|n| (n, n)),
            Some((a, b)) => {
                let low = if a.is_empty() { Some(0) } else { a.parse().ok() };
                low.zip(if b.is_empty() { Some(usize::MAX) } else { b.parse().ok() })
            }
        }?;
        self.at = end;
        Some(counts)
    }
    fn escape(&mut self) -> Res<Node> {
        let Some(c) = self.peek() else { return self.fail("bad escape (end of pattern)") };
        self.at += 1;
        Ok(match c {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' => Node::Set(vec![Item::Class(c)], false),
            'b' => Node::Word(true),
            'B' => Node::Word(false),
            'A' => Node::TextStart,
            'Z' => Node::TextEnd,
            '1'..='9' => self.numbered(c)?,
            _ => Node::Char(self.plain_escape(c)?),
        })
    }
    /// Up to `most` more octal digits added to `code`
    fn octal(&mut self, mut code: u32, most: usize) -> Res<char> {
        for _ in 0..most {
            let Some(digit) = self.peek().and_then(|c| c.to_digit(8)) else { break };
            code = code * 8 + digit;
            self.at += 1;
        }
        match char::from_u32(code).filter(|_| code <= 0o377) {
            Some(c) => Ok(c),
            None => self.fail("octal escape value outside of range 0-0o377"),
        }
    }
    /// `\1` to `\99` name a group, three octal digits a character
    fn numbered(&mut self, first: char) -> Res<Node> {
        let next = self.peek().filter(char::is_ascii_digit);
        let third = self.chars.get(self.at + 1).copied();
        let octal = |c: char| c.is_digit(8);
        if next.is_some_and(octal) && octal(first) && third.is_some_and(octal) {
            return Ok(Node::Char(self.octal(first as u32 - '0' as u32, 2)?));
        }
        let mut group = first as usize - '0' as usize;
        if let Some(d) = next {
            group = group * 10 + (d as usize - '0' as usize);
            self.at += 1;
        }
        if group >= self.names.len() {
            return self.fail(&format!("invalid group reference {group}"));
        }
        if self.open.contains(&group) {
            return self.fail("cannot refer to an open group");
        }
        Ok(Node::Back(group))
    }
    fn plain_escape(&mut self, c: char) -> Res<char> {
        Ok(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'f' => '\x0c',
            'v' => '\x0b',
            'a' => '\x07',
            '0' => self.octal(0, 2)?,
            'x' | 'u' | 'U' => {
                let n = match c {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let digits: String = self.chars[self.at..].iter().take(n).collect();
                self.at += n;
                let code = u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32);
                return code.map_or_else(|| self.fail("incomplete escape"), Ok);
            }
            c if c.is_ascii_alphabetic() => return self.fail(&format!("bad escape \\{c}")),
            c => c,
        })
    }
    /// An escape inside `[...]`, where digits are always octal
    fn class_escape(&mut self, e: char) -> Res<char> {
        match e {
            'b' => Ok('\x08'),
            '0'..='7' => self.octal(e as u32 - '0' as u32, 2),
            '8' | '9' => self.fail(&format!("bad escape \\{e}")),
            _ => self.plain_escape(e),
        }
    }
    /// What may follow `(?` other than the groups handled here
    fn extension<T>(&mut self) -> Res<T> {
        let rest: String = self.chars[self.at + 1..].iter().collect();
        let named = [("#", "comments"), ("P=", "(?P=name)"), ("(", "conditional groups"), (">", "atomic groups")];
        if let Some((_, what)) = named.iter().find(|(start, _)| rest.starts_with(start)) {
            return self.lacks(&format!("{what} in a pattern"));
        }
        let flags = rest.chars().take_while(|c| "aiLmsux-".contains(*c)).count();
        match rest.chars().nth(flags) {
            Some(':') if flags > 0 => self.lacks("an inline flag for one part of a pattern"),
            Some(')') if flags > 0 => self.fail("global flags not at the start of the expression"),
            _ => self.fail("unknown extension"),
        }
    }
    /// `(?i)` and the like at the start of the pattern, as the bits they stand for
    fn global_flags(&mut self, bytes: bool) -> Res<i64> {
        let mut bits = 0;
        while self.chars[self.at..].starts_with(&['(', '?']) {
            let letters: Vec<char> = self.chars[self.at + 2..].iter().take_while(|c| "aiLmsux".contains(**c)).copied().collect();
            let end = self.at + 2 + letters.len();
            if letters.is_empty() || self.chars.get(end) != Some(&')') {
                break;
            }
            for letter in letters {
                bits |= match letter {
                    'i' => IGNORECASE,
                    'm' => MULTILINE,
                    's' => DOTALL,
                    'a' => ASCII,
                    'u' if !bytes => 0,
                    other => return self.lacks(&format!("the inline flag {other} in a pattern")),
                };
            }
            self.at = end + 1;
        }
        Ok(bits)
    }
    fn set(&mut self) -> Res<Node> {
        let negated = self.eat("^");
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let Some(c) = self.peek() else { return self.fail("unterminated character set") };
            self.at += 1;
            if c == ']' && !first {
                return Ok(Node::Set(items, negated));
            }
            first = false;
            let start = self.at - 1;
            let mut low = c;
            if c == '\\' {
                let e = self.peek().unwrap_or('\\');
                self.at += 1;
                if "dDwWsS".contains(e) {
                    if self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']') {
                        self.at += if self.chars[self.at + 1] == '\\' { 3 } else { 2 };
                        return self.bad_range(start);
                    }
                    items.push(Item::Class(e));
                    continue;
                }
                low = self.class_escape(e)?;
            }
            let mut high = low;
            if self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']') {
                self.at += 1;
                high = self.chars[self.at];
                self.at += 1;
                if high == '\\' {
                    let e = self.peek().unwrap_or('\\');
                    self.at += 1;
                    if "dDwWsS".contains(e) {
                        return self.bad_range(start);
                    }
                    high = self.class_escape(e)?;
                }
                if high < low {
                    return self.bad_range(start);
                }
            }
            items.push(Item::Range(low, high));
        }
    }
    /// `[z-a]`, or a range from or to a class such as `\d`
    fn bad_range<T>(&mut self, start: usize) -> Res<T> {
        let range: String = self.chars[start..self.at.min(self.chars.len())].iter().collect();
        self.at = start;
        self.fail(&format!("bad character range {range}"))
    }
    fn behind(&mut self, want: bool) -> Res<Node> {
        let inner = self.either()?;
        match self.width(&inner)? {
            Some(width) => Ok(Node::Behind(Box::new(inner), width, want)),
            None => Err(Exc::new("re.error", "look-behind requires fixed-width pattern")),
        }
    }
    /// How many characters a part always matches, if it is always as many
    fn width(&self, node: &Node) -> Res<Option<usize>> {
        Ok(match node {
            Node::Char(_) | Node::Any | Node::Set(..) => Some(1),
            Node::Group(inner, _) => self.width(inner)?,
            Node::Seq(nodes) => {
                let all = nodes.iter().map(|n| self.width(n)).collect::<Res<Vec<_>>>()?;
                all.into_iter().sum()
            }
            Node::Or(options) => {
                let all = options.iter().map(|n| self.width(n)).collect::<Res<Vec<_>>>()?;
                let first = all.first().copied().flatten();
                first.filter(|_| all.iter().all(|w| *w == first))
            }
            Node::Repeat(_, _, 0, _) => Some(0),
            Node::Repeat(inner, low, high, _) => self.width(inner)?.filter(|w| low == high || *w == 0).map(|w| w * low),
            Node::Back(_) => return self.lacks("a group repeated in a lookbehind in a pattern"),
            _ => Some(0),
        })
    }
    fn atom(&mut self) -> Res<Node> {
        let c = self.chars[self.at];
        let start = self.at;
        self.at += 1;
        Ok(match c {
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '[' => self.set()?,
            '\\' => self.escape()?,
            '(' => {
                let node = if self.eat("?:") {
                    Node::Group(Box::new(self.either()?), None)
                } else if self.eat("?=") {
                    Node::Look(Box::new(self.either()?), true)
                } else if self.eat("?!") {
                    Node::Look(Box::new(self.either()?), false)
                } else if self.eat("?<=") {
                    self.behind(true)?
                } else if self.eat("?<!") {
                    self.behind(false)?
                } else {
                    let name = if self.eat("?P<") {
                        let start = self.at;
                        while self.peek().is_some_and(|c| c != '>') {
                            self.at += 1;
                        }
                        self.at += 1;
                        Some(self.chars[start..(self.at - 1).min(self.chars.len())].iter().collect())
                    } else {
                        None
                    };
                    if self.peek() == Some('?') {
                        return self.extension();
                    }
                    self.names.push(name);
                    let number = self.names.len() - 1;
                    self.open.push(number);
                    let inner = self.either()?;
                    self.open.pop();
                    Node::Group(Box::new(inner), Some(number))
                };
                if !self.eat(")") {
                    self.at = start;
                    return self.fail("missing ), unterminated subpattern");
                }
                node
            }
            '*' | '+' | '?' => {
                self.at = start;
                return self.fail("nothing to repeat");
            }
            c => Node::Char(c),
        })
    }
}

#[derive(Clone, Copy)]
struct Flags {
    ignore_case: bool,
    multiline: bool,
    dotall: bool,
    /// Set for a pattern made of bytes
    ascii: bool,
}

pub const IGNORECASE: i64 = 2;
pub const MULTILINE: i64 = 8;
pub const DOTALL: i64 = 16;
const ASCII: i64 = 256;
/// The flag bits this matcher follows: ignore case, multiline, dot all, Unicode
/// and ASCII
const FOLLOWED: i64 = IGNORECASE | MULTILINE | DOTALL | 32 | ASCII;

/// A compiled pattern
#[derive(Clone)]
pub struct Pattern(Rc<PatternObj>);

struct PatternObj {
    text: Str,
    node: Node,
    flags: Flags,
    names: Vec<Option<String>>,
}

#[derive(Clone)]
struct State {
    spans: Vec<Option<(usize, usize)>>,
    last: Option<usize>,
}

struct Run<'a> {
    text: &'a [char],
    flags: Flags,
}

type Next<'n> = &'n mut dyn FnMut(usize, &mut State) -> Option<usize>;

impl Run<'_> {
    fn same(&self, a: char, b: char) -> bool {
        if a == b || !self.flags.ignore_case {
            return a == b;
        }
        if self.flags.ascii { a.eq_ignore_ascii_case(&b) } else { a.to_lowercase().eq(b.to_lowercase()) }
    }
    fn in_set(&self, items: &[Item], c: char) -> bool {
        let hit = |c: char| {
            items.iter().any(|item| match item {
                Item::Range(a, b) => (*a..=*b).contains(&c),
                Item::Class(class) => in_class(*class, c, self.flags.ascii),
            })
        };
        if self.flags.ascii {
            return hit(c) || (self.flags.ignore_case && (hit(c.to_ascii_lowercase()) || hit(c.to_ascii_uppercase())));
        }
        hit(c) || (self.flags.ignore_case && (c.to_lowercase().any(hit) || c.to_uppercase().any(hit)))
    }
    /// The width of a match of a one-character node, or None if it is not one
    fn single(&self, node: &Node, at: usize) -> Option<bool> {
        let c = self.text.get(at);
        match node {
            Node::Char(want) => Some(c.is_some_and(|c| self.same(*want, *c))),
            Node::Any => Some(c.is_some_and(|c| self.flags.dotall || *c != '\n')),
            Node::Set(items, negated) => Some(c.is_some_and(|c| self.in_set(items, *c) != *negated)),
            _ => None,
        }
    }
    fn is_word(&self, at: Option<usize>) -> bool {
        at.and_then(|i| self.text.get(i)).is_some_and(|c| in_class('w', *c, self.flags.ascii))
    }
    fn seq(&self, nodes: &[Node], at: usize, state: &mut State, next: Next) -> Option<usize> {
        match nodes.split_first() {
            None => next(at, state),
            Some((first, rest)) => self.go(first, at, state, &mut |at, state| self.seq(rest, at, state, next)),
        }
    }
    fn repeat(&self, node: &Node, counts: (usize, usize, bool), done: usize, at: usize, state: &mut State, next: Next) -> Option<usize> {
        let (low, high, greedy) = counts;
        if done >= low && !greedy {
            let saved = state.clone();
            if let Some(end) = next(at, state) {
                return Some(end);
            }
            *state = saved;
        }
        if done < high {
            let saved = state.clone();
            let hit = self.go(node, at, state, &mut |to, state| {
                if to == at && done >= low {
                    return None;
                }
                self.repeat(node, counts, done + 1, to, state, next)
            });
            if hit.is_some() {
                return hit;
            }
            *state = saved;
        }
        if done >= low && greedy { next(at, state) } else { None }
    }
    fn go(&self, node: &Node, at: usize, state: &mut State, next: Next) -> Option<usize> {
        if let Some(hit) = self.single(node, at) {
            return if hit { next(at + 1, state) } else { None };
        }
        let line_start = at == 0 || (self.flags.multiline && self.text[at - 1] == '\n');
        let n = self.text.len();
        let line_end = at == n || (at + 1 == n && self.text[at] == '\n') || (self.flags.multiline && self.text[at] == '\n');
        let holds = match node {
            Node::Start => line_start,
            Node::End => line_end,
            Node::TextStart => at == 0,
            Node::TextEnd => at == n,
            Node::Word(want) => (self.is_word(at.checked_sub(1)) != self.is_word(Some(at))) == *want,
            Node::Look(inner, want) => {
                let mut trial = state.clone();
                let hit = self.go(inner, at, &mut trial, &mut |to, _| Some(to)).is_some();
                if hit && *want {
                    *state = trial;
                }
                hit == *want
            }
            Node::Behind(inner, width, want) => {
                let mut trial = state.clone();
                let start = at.checked_sub(*width);
                let hit = start.is_some_and(|start| {
                    self.go(inner, start, &mut trial, &mut |to, _| (to == at).then_some(to)).is_some()
                });
                if hit && *want {
                    *state = trial;
                }
                hit == *want
            }
            Node::Back(group) => {
                let Some((a, b)) = state.spans.get(*group).copied().flatten() else { return None };
                let same = at + b - a <= n && (0..b - a).all(|i| self.same(self.text[a + i], self.text[at + i]));
                return if same { next(at + b - a, state) } else { None };
            }
            Node::Seq(nodes) => return self.seq(nodes, at, state, next),
            Node::Or(options) => {
                for option in options {
                    let saved = state.clone();
                    if let Some(end) = self.go(option, at, state, next) {
                        return Some(end);
                    }
                    *state = saved;
                }
                return None;
            }
            Node::Group(inner, None) => return self.go(inner, at, state, next),
            Node::Group(inner, Some(group)) => {
                return self.go(inner, at, state, &mut |to, state| {
                    let saved = state.clone();
                    state.spans[*group] = Some((at, to));
                    state.last = Some(*group);
                    let end = next(to, state);
                    if end.is_none() {
                        *state = saved;
                    }
                    end
                });
            }
            Node::Repeat(inner, low, high, greedy) => {
                // One character at a time needs no recursion
                if self.single(inner, at).is_some() {
                    let most = (0..*high).take_while(|i| self.single(inner, at + i) == Some(true)).count();
                    if most < *low {
                        return None;
                    }
                    let mut try_at = |count: usize| {
                        let saved = state.clone();
                        let end = next(at + count, state);
                        if end.is_none() {
                            *state = saved;
                        }
                        end
                    };
                    return if *greedy { (*low..=most).rev().find_map(&mut try_at) } else { (*low..=most).find_map(&mut try_at) };
                }
                return self.repeat(inner, (*low, *high, *greedy), 0, at, state, next);
            }
            _ => false,
        };
        if holds { next(at, state) } else { None }
    }
}

pub fn compile(text: &Str, flags: i64) -> Res<Pattern> {
    build(text, flags, false)
}

fn build(text: &Str, flags: i64, ascii: bool) -> Res<Pattern> {
    match parse(text, flags, ascii) {
        Err(problem) if problem.is(LACKING) => cannot(&problem.py_str()),
        made => made,
    }
}

fn parse(text: &str, flags: i64, bytes: bool) -> Res<Pattern> {
    let mut parser = Parser { chars: text.chars().collect(), at: 0, names: vec![None], open: Vec::new() };
    let flags = flags | parser.global_flags(bytes)?;
    if flags & !FOLLOWED != 0 {
        return parser.lacks("this re flag");
    }
    let node = parser.either()?;
    if parser.at < parser.chars.len() {
        return parser.fail("unbalanced parenthesis");
    }
    let flags = Flags {
        ignore_case: flags & IGNORECASE != 0,
        multiline: flags & MULTILINE != 0,
        dotall: flags & DOTALL != 0,
        ascii: bytes || flags & ASCII != 0,
    };
    Ok(Pattern(Rc::new(PatternObj { text: Str::from(text), node, flags, names: parser.names })))
}

/// What in a pattern written out in the source this matcher does not have
pub fn unsupported(pattern: &str, bytes: bool) -> Option<String> {
    let problem = parse(pattern, 0, bytes).err()?;
    problem.is(LACKING).then(|| problem.py_str())
}

impl Pattern {
    pub fn pattern(&self) -> Str {
        self.0.text.clone()
    }
    fn try_at(&self, text: &Rc<Vec<char>>, at: usize, full: bool) -> Option<Match> {
        let run = Run { text, flags: self.0.flags };
        let mut state = State { spans: vec![None; self.0.names.len()], last: None };
        let mut found = None;
        let end = run.go(&self.0.node, at, &mut state, &mut |to, state| {
            if full && to != text.len() {
                return None;
            }
            found = Some(state.clone());
            Some(to)
        })?;
        let mut state = found?;
        state.spans[0] = Some((at, end));
        Some(Match(Rc::new(MatchObj { text: text.clone(), state, names: self.0.names.clone() })))
    }
    fn find_from(&self, text: &Rc<Vec<char>>, from: usize) -> Option<Match> {
        (from..=text.len()).find_map(|at| self.try_at(text, at, false))
    }
    /// `match`, `fullmatch` and `search` from a place in the text on
    pub fn match_from(&self, text: &Str, from: i64) -> Option<Match> {
        let text = Rc::new(text.chars().collect::<Vec<char>>());
        self.try_at(&text, (from.max(0) as usize).min(text.len()), false)
    }
    pub fn fullmatch_from(&self, text: &Str, from: i64) -> Option<Match> {
        let text = Rc::new(text.chars().collect::<Vec<char>>());
        self.try_at(&text, (from.max(0) as usize).min(text.len()), true)
    }
    pub fn search_from(&self, text: &Str, from: i64) -> Option<Match> {
        let text = Rc::new(text.chars().collect::<Vec<char>>());
        self.find_from(&text, (from.max(0) as usize).min(text.len()))
    }
    pub fn match_(&self, text: &Str) -> Option<Match> {
        self.try_at(&Rc::new(text.chars().collect()), 0, false)
    }
    pub fn fullmatch(&self, text: &Str) -> Option<Match> {
        self.try_at(&Rc::new(text.chars().collect()), 0, true)
    }
    pub fn search(&self, text: &Str) -> Option<Match> {
        self.find_from(&Rc::new(text.chars().collect()), 0)
    }
    pub fn finditer(&self, text: &Str) -> List<Match> {
        let text = Rc::new(text.chars().collect::<Vec<char>>());
        let (mut out, mut at) = (Vec::new(), 0);
        while let Some(hit) = self.find_from(&text, at) {
            let (start, end) = hit.range(0).unwrap_or((at, at));
            at = if end == start { end + 1 } else { end };
            out.push(hit);
            if at > text.len() {
                break;
            }
        }
        List::new(out)
    }
    /// The one group, or the whole match when the pattern has no groups
    pub fn findall(&self, text: &Str) -> List<Str> {
        if self.0.names.len() > 2 {
            cannot("findall with several groups in a pattern that is not written out");
        }
        let group = usize::from(self.0.names.len() == 2);
        List::collect(self.finditer(text).iter().map(|m| m.part(group).unwrap_or(s(""))))
    }
    pub fn groups(&self) -> usize {
        self.0.names.len() - 1
    }
    pub fn findall_groups(&self, text: &Str) -> List<Tup<Str>> {
        let row = |m: Match| Tup::new((1..self.0.names.len()).map(|i| m.part(i).unwrap_or(s(""))).collect());
        List::collect(self.finditer(text).iter().map(row))
    }
    pub fn sub_with(&self, mut make: impl FnMut(Match) -> Res<Str>, text: &Str, limit: i64) -> Res<Str> {
        let chars: Vec<char> = text.chars().collect();
        let (mut out, mut at) = (String::new(), 0);
        for (i, hit) in self.finditer(text).iter().enumerate() {
            if limit > 0 && i as i64 >= limit {
                break;
            }
            let (start, end) = hit.range(0).unwrap_or((at, at));
            out.extend(&chars[at..start]);
            out.push_str(&make(hit)?);
            at = end;
        }
        out.extend(&chars[at..]);
        Ok(Str::from(out))
    }
    pub fn sub(&self, new: &Str, text: &Str, limit: i64) -> Res<Str> {
        // Python reads the replacement first, so a bad one fails with no match
        let pieces = self.template(new)?;
        let filled = |m: Match| {
            let one = |piece: &Piece| match piece {
                Piece::Text(text) => text.clone(),
                Piece::Group(group) => m.part(*group).map_or(String::new(), |part| part.to_string()),
            };
            Ok(Str::from(pieces.iter().map(one).collect::<String>()))
        };
        self.sub_with(filled, text, limit)
    }
    /// The replacement text of `sub`, with Python's rules for backslashes
    fn template(&self, new: &str) -> Res<Vec<Piece>> {
        let mut parser = Parser { chars: new.chars().collect(), at: 0, names: self.0.names.clone(), open: Vec::new() };
        let mut pieces = Vec::new();
        while let Some(c) = parser.peek() {
            parser.at += 1;
            if c != '\\' {
                pieces.push(Piece::Text(c.to_string()));
                continue;
            }
            let Some(e) = parser.peek() else { return parser.fail("bad escape (end of pattern)") };
            parser.at += 1;
            pieces.push(match e {
                'g' => Piece::Group(parser.named_group()?),
                '0' => Piece::Text(parser.octal(0, 2)?.to_string()),
                '1'..='9' => match parser.numbered(e)? {
                    Node::Char(c) => Piece::Text(c.to_string()),
                    Node::Back(group) => Piece::Group(group),
                    _ => return parser.fail("bad escape"),
                },
                'a' | 'b' | 'f' | 'n' | 'r' | 't' | 'v' => Piece::Text(match e {
                    'b' => "\x08".to_string(),
                    _ => parser.plain_escape(e)?.to_string(),
                }),
                '\\' => Piece::Text("\\".to_string()),
                e if e.is_ascii_alphabetic() => return parser.fail(&format!("bad escape \\{e}")),
                e => Piece::Text(format!("\\{e}")),
            });
        }
        Ok(pieces)
    }
    pub fn split(&self, text: &Str, limit: i64) -> List<Str> {
        let chars: Vec<char> = text.chars().collect();
        let (mut out, mut at) = (Vec::new(), 0);
        let most = match limit {
            0 => usize::MAX,
            n => n.max(0) as usize,
        };
        for hit in self.finditer(text).iter().take(most) {
            let (start, end) = hit.range(0).unwrap_or((at, at));
            out.push(Str::from(chars[at..start].iter().collect::<String>()));
            for group in 1..self.0.names.len() {
                match hit.part(group) {
                    Some(part) => out.push(part),
                    None => cannot("a split group that matched nothing"),
                }
            }
            at = end;
        }
        out.push(Str::from(chars[at..].iter().collect::<String>()));
        List::new(out)
    }
}

impl Object for Pattern {
    fn class_name(&self) -> &'static str {
        "Pattern"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Pattern"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("re.compile({})", str_repr(&self.0.text))
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let most = match name {
            "findall" | "finditer" | "search" | "match" | "fullmatch" => 1,
            "split" => 2,
            "sub" => 3,
            _ => cannot(&format!("Pattern.{name} on a value of unknown type")),
        };
        check_count(name, &args, most)?;
        let text = |i: usize| args.get(i).map_or_else(|| Err(missing(name)), Str::from_value);
        let int = |i: usize| args.get(i).map_or(Ok(0), i64::from_value);
        Ok(match name {
            "search" => self.search(&text(0)?).to_value(),
            "match" => self.match_(&text(0)?).to_value(),
            "fullmatch" => self.fullmatch(&text(0)?).to_value(),
            "findall" => self.findall(&text(0)?).into_value(),
            "finditer" => self.finditer(&text(0)?).into_value(),
            "split" => self.split(&text(0)?, int(1)?).into_value(),
            _ => {
                if matches!(args.first(), Some(Value::Func(_))) {
                    cannot("Pattern.sub with a function on a value of unknown type");
                }
                self.sub(&text(0)?, &text(1)?, int(2)?)?.to_value()
            }
        })
    }
}

fn missing(name: &str) -> Exc {
    Exc::new("TypeError", &format!("{name}() is missing an argument"))
}

fn check_count(name: &str, args: &[Value], most: usize) -> Res<()> {
    if args.len() <= most {
        return Ok(());
    }
    Err(Exc::new("TypeError", &format!("{name}() takes at most {most} arguments ({} given)", args.len())))
}

enum Piece {
    Text(String),
    Group(usize),
}

impl Parser {
    /// The `<name>` or `<number>` after `\g` in a replacement
    fn named_group(&mut self) -> Res<usize> {
        if !self.eat("<") {
            return self.fail("missing <");
        }
        let start = self.at;
        while self.peek().is_some_and(|c| c != '>') {
            self.at += 1;
        }
        let name: String = self.chars[start..self.at].iter().collect();
        if !self.eat(">") {
            return self.fail("missing >, unterminated name");
        }
        if let Ok(number) = name.parse::<usize>() {
            return if number < self.names.len() { Ok(number) } else { self.fail(&format!("invalid group reference {number}")) };
        }
        match self.names.iter().position(|n| n.as_deref() == Some(&name)) {
            Some(number) => Ok(number),
            None => Err(Exc::new("IndexError", &format!("unknown group name '{name}'"))),
        }
    }
}

/// One match
#[derive(Clone)]
pub struct Match(Rc<MatchObj>);

struct MatchObj {
    text: Rc<Vec<char>>,
    state: State,
    names: Vec<Option<String>>,
}

impl Match {
    fn range(&self, group: usize) -> Option<(usize, usize)> {
        self.0.state.spans.get(group).copied().flatten()
    }
    fn part(&self, group: usize) -> Option<Str> {
        self.range(group).map(|(a, b)| Str::from(self.0.text[a..b].iter().collect::<String>()))
    }
    fn number(&self, group: &Value) -> Res<usize> {
        let missing = || Exc::new("IndexError", "no such group");
        match group {
            Value::Int(i) => usize::try_from(*i).ok().filter(|i| *i < self.0.names.len()).ok_or_else(missing),
            other => {
                let name = other.py_str();
                self.0.names.iter().position(|n| n.as_deref() == Some(&name)).ok_or_else(missing)
            }
        }
    }
    pub fn whole(&self) -> Str {
        self.part(0).unwrap_or(s(""))
    }
    pub fn group(&self, group: &Value) -> Res<Option<Str>> {
        Ok(self.part(self.number(group)?))
    }
    pub fn groups(&self) -> Tup<Option<Str>> {
        Tup::new((1..self.0.names.len()).map(|i| self.part(i)).collect())
    }
    pub fn groupdict(&self) -> Dict<Str, Option<Str>> {
        let named = self.0.names.iter().enumerate().filter_map(|(i, n)| Some((Str::from(n.as_deref()?), self.part(i))));
        Dict::collect(named)
    }
    pub fn lastindex(&self) -> Option<i64> {
        self.0.state.last.map(|i| i as i64)
    }
    pub fn lastgroup(&self) -> Option<Str> {
        self.0.names[self.0.state.last?].as_deref().map(Str::from)
    }
    pub fn start(&self, group: &Value) -> Res<i64> {
        Ok(self.range(self.number(group)?).map_or(-1, |(a, _)| a as i64))
    }
    pub fn end(&self, group: &Value) -> Res<i64> {
        Ok(self.range(self.number(group)?).map_or(-1, |(_, b)| b as i64))
    }

}

impl Object for Match {
    fn class_name(&self) -> &'static str {
        "Match"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Match"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        let (start, end) = self.range(0).unwrap_or((0, 0));
        let found: String = self.0.text[start..end].iter().collect();
        let shown: String = str_repr(&found).chars().take(50).collect();
        format!("<re.Match object; span=({start}, {end}), match={shown}>")
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let group = |i: usize| args.get(i).cloned().unwrap_or(Value::Int(0));
        Ok(match name {
            "group" if args.len() < 2 => self.group(&group(0))?.to_value(),
            "start" | "end" => {
                check_count(name, &args, 1)?;
                let at = if name == "start" { self.start(&group(0))? } else { self.end(&group(0))? };
                at.to_value()
            }
            "groups" if args.is_empty() => self.groups().into_value(),
            "groupdict" if args.is_empty() => self.groupdict().into_value(),
            _ => cannot(&format!("Match.{name} with these arguments on a value of unknown type")),
        })
    }
}

// ---------------------------------------------------- patterns of bytes ----

/// Each byte as the one character with its number, so one matcher serves both
fn widened(data: &[u8]) -> Str {
    Str::from(data.iter().map(|c| *c as char).collect::<String>())
}
fn narrowed(text: impl Iterator<Item = char>) -> Bytes {
    Bytes::from(text.map(|c| c as u8).collect::<Vec<u8>>())
}

/// A compiled pattern made of bytes
#[derive(Clone)]
pub struct BytesPattern(Pattern);

pub fn compile_bytes(pattern: &Bytes, flags: i64) -> Res<BytesPattern> {
    if pattern.windows(2).any(|w| w[0] == b'\\' && matches!(w[1], b'u' | b'U' | b'N')) {
        cannot("this escape in a bytes pattern");
    }
    build(&widened(pattern), flags, true).map(BytesPattern)
}

/// The pattern of a `str`, when the type of the pattern is only known at run time
pub fn text_pattern(value: &Value) -> Res<Str> {
    if let Value::Bytes(_) = value {
        cannot("a bytes pattern whose type is not known at conversion time");
    }
    Str::from_value(value)
}

/// `re.split` and `re.findall` where neither the pattern nor the text has a type
/// known at conversion time
pub fn with_any(name: &str, pattern: &Value, text: &Value, limit: i64, flags: i64) -> Res<List<Value>> {
    let args = if name == "split" { vec![text.clone(), Value::Int(limit)] } else { vec![text.clone()] };
    let made = match pattern {
        Value::Bytes(data) => compile_bytes(data, flags)?.call(name, args)?,
        Value::Obj(compiled) => compiled.call(name, args)?,
        _ => compile(&Str::from_value(pattern)?, flags)?.call(name, args)?,
    };
    List::<Value>::from_value(&made)
}

impl BytesPattern {
    pub fn split(&self, data: &Bytes, limit: i64) -> Res<List<Bytes>> {
        let (mut out, mut at) = (Vec::new(), 0);
        let most = match limit {
            0 => usize::MAX,
            n => n.max(0) as usize,
        };
        for hit in self.0.finditer(&widened(data)).iter().take(most) {
            let (start, end) = hit.range(0).unwrap_or((at, at));
            out.push(Bytes::from(&data[at..start]));
            for group in 1..=self.0.groups() {
                match hit.part(group) {
                    Some(part) => out.push(narrowed(part.chars())),
                    None => cannot("a split group that matched nothing"),
                }
            }
            at = end;
        }
        out.push(Bytes::from(&data[at..]));
        Ok(List::new(out))
    }
    pub fn findall(&self, data: &Bytes) -> Res<List<Bytes>> {
        if self.0.groups() > 1 {
            cannot("findall with several groups in a bytes pattern");
        }
        Ok(List::collect(self.0.findall(&widened(data)).iter().map(|part| narrowed(part.chars()))))
    }
}

impl Object for BytesPattern {
    fn class_name(&self) -> &'static str {
        "Pattern"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Pattern"]
    }
    fn address(&self) -> usize {
        self.0.address()
    }
    fn obj_repr(&self) -> String {
        format!("re.compile({})", bytes_repr(&narrowed(self.0 .0.text.chars())))
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        let data = |i: usize| args.get(i).map_or_else(|| Err(missing(name)), Bytes::from_value);
        Ok(match name {
            "split" => {
                check_count(name, &args, 2)?;
                self.split(&data(0)?, args.get(1).map_or(Ok(0), i64::from_value)?)?.into_value()
            }
            "findall" => {
                check_count(name, &args, 1)?;
                self.findall(&data(0)?)?.into_value()
            }
            _ => cannot(&format!("Pattern.{name} of a bytes pattern on a value of unknown type")),
        })
    }
}

/// `re.escape`
pub fn escape(text: &Str) -> Str {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "()[]{}?*+-|^$\\.&~# \t\n\r\x0b\x0c".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    Str::from(out)
}
