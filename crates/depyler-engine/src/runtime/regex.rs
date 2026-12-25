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
    Back(usize),
}

#[derive(Clone, Debug)]
enum Item {
    Range(char, char),
    Class(char),
}

fn in_class(class: char, c: char) -> bool {
    match class {
        'd' => c.is_numeric() && !c.is_alphabetic(),
        'D' => !in_class('d', c),
        'w' => c.is_alphanumeric() || c == '_',
        'W' => !in_class('w', c),
        's' => c.is_whitespace(),
        _ => !c.is_whitespace(),
    }
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    names: Vec<Option<String>>,
}

impl Parser {
    fn fail<T>(&self, what: &str) -> Res<T> {
        Err(Exc::new("error", &format!("{what} at position {}", self.at)))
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
        loop {
            let (low, high) = match self.peek() {
                Some('*') => (0, usize::MAX),
                Some('+') => (1, usize::MAX),
                Some('?') => (0, 1),
                Some('{') => match self.counts() {
                    Some(counts) => counts,
                    None => return Ok(atom),
                },
                _ => return Ok(atom),
            };
            self.at += 1;
            let greedy = !self.eat("?");
            atom = Node::Repeat(Box::new(atom), low, high, greedy);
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
            '1'..='9' => Node::Back(c as usize - '0' as usize),
            _ => Node::Char(self.plain_escape(c)?),
        })
    }
    fn plain_escape(&mut self, c: char) -> Res<char> {
        Ok(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'f' => '\x0c',
            'v' => '\x0b',
            '0' => '\0',
            'x' | 'u' => {
                let n = if c == 'x' { 2 } else { 4 };
                let digits: String = self.chars[self.at..].iter().take(n).collect();
                self.at += n;
                let code = u32::from_str_radix(&digits, 16).ok().and_then(char::from_u32);
                return code.map_or_else(|| self.fail("incomplete escape"), Ok);
            }
            c if c.is_ascii_alphabetic() => return self.fail(&format!("bad escape \\{c}")),
            c => c,
        })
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
            let mut low = c;
            if c == '\\' {
                let e = self.peek().unwrap_or('\\');
                self.at += 1;
                if "dDwWsS".contains(e) {
                    items.push(Item::Class(e));
                    continue;
                }
                low = if e == 'b' { '\x08' } else { self.plain_escape(e)? };
            }
            let mut high = low;
            if self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']') {
                self.at += 1;
                high = self.chars[self.at];
                self.at += 1;
                if high == '\\' {
                    let e = self.peek().unwrap_or('\\');
                    self.at += 1;
                    high = self.plain_escape(e)?;
                }
            }
            items.push(Item::Range(low, high));
        }
    }
    fn atom(&mut self) -> Res<Node> {
        let c = self.chars[self.at];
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
                        return self.fail("unknown extension");
                    }
                    self.names.push(name);
                    let number = self.names.len() - 1;
                    Node::Group(Box::new(self.either()?), Some(number))
                };
                if !self.eat(")") {
                    return self.fail("missing ), unterminated subpattern");
                }
                node
            }
            '*' | '+' | '?' => return self.fail("nothing to repeat"),
            c => Node::Char(c),
        })
    }
}

#[derive(Clone, Copy)]
struct Flags {
    ignore_case: bool,
    multiline: bool,
    dotall: bool,
}

pub const IGNORECASE: i64 = 2;
pub const MULTILINE: i64 = 8;
pub const DOTALL: i64 = 16;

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
        a == b || (self.flags.ignore_case && a.to_lowercase().eq(b.to_lowercase()))
    }
    fn in_set(&self, items: &[Item], c: char) -> bool {
        let hit = |c: char| {
            items.iter().any(|item| match item {
                Item::Range(a, b) => (*a..=*b).contains(&c),
                Item::Class(class) => in_class(*class, c),
            })
        };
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
        at.and_then(|i| self.text.get(i)).is_some_and(|c| in_class('w', *c))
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
    let mut parser = Parser { chars: text.chars().collect(), at: 0, names: vec![None] };
    let node = parser.either()?;
    if parser.at < parser.chars.len() {
        return parser.fail("unbalanced parenthesis");
    }
    let flags = Flags { ignore_case: flags & 2 != 0, multiline: flags & 8 != 0, dotall: flags & 16 != 0 };
    Ok(Pattern(Rc::new(PatternObj { text: text.clone(), node, flags, names: parser.names })))
}

impl Pattern {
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
        self.sub_with(|m| m.expand(new), text, limit)
    }
    pub fn split(&self, text: &Str) -> List<Str> {
        let chars: Vec<char> = text.chars().collect();
        let (mut out, mut at) = (Vec::new(), 0);
        for hit in self.finditer(text).iter() {
            let (start, end) = hit.range(0).unwrap_or((at, at));
            out.push(Str::from(chars[at..start].iter().collect::<String>()));
            out.extend((1..self.0.names.len()).map(|i| hit.part(i).unwrap_or(s(""))));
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
    pub fn lastgroup(&self) -> Option<Str> {
        self.0.names[self.0.state.last?].as_deref().map(Str::from)
    }
    pub fn start(&self, group: &Value) -> Res<i64> {
        Ok(self.range(self.number(group)?).map_or(-1, |(a, _)| a as i64))
    }
    pub fn end(&self, group: &Value) -> Res<i64> {
        Ok(self.range(self.number(group)?).map_or(-1, |(_, b)| b as i64))
    }
    /// Fill `\1` and `\g<name>` in replacement text
    fn expand(&self, new: &Str) -> Res<Str> {
        if !new.contains('\\') {
            return Ok(new.clone());
        }
        let mut out = String::new();
        let mut chars = new.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '\\' {
                out.push(c);
                continue;
            }
            let group = match chars.next() {
                Some('g') => {
                    chars.next();
                    let name: String = chars.by_ref().take_while(|c| *c != '>').collect();
                    name.parse().map_or_else(|_| Value::Str(Str::from(name)), Value::Int)
                }
                Some(d) if d.is_ascii_digit() => Value::Int(d as i64 - '0' as i64),
                Some('n') => {
                    out.push('\n');
                    continue;
                }
                other => {
                    out.extend(other);
                    continue;
                }
            };
            out.push_str(&self.group(&group)?.unwrap_or(s("")));
        }
        Ok(Str::from(out))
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
}
