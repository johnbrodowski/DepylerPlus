// `argparse`, following CPython's `Lib/argparse.py`: what is parsed, what is
// refused, and the usage and help text
use super::*;

pub type Convert = Rc<dyn Fn(Str) -> Res<Value>>;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Store,
    StoreTrue,
    StoreFalse,
    StoreConst,
    Append,
    Count,
    Help,
    Version,
    Command,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Nargs {
    Flag,
    Single,
    Optional,
    ZeroOrMore,
    OneOrMore,
    Exactly(usize),
    /// A command and all that follows it
    Command,
}

/// Which `formatter_class` lays out the help
#[derive(Clone, Copy, PartialEq)]
pub enum Layout {
    Plain,
    RawDescription,
    RawText,
    ShowDefaults,
}

/// What `ArgumentParser(...)` was given
#[derive(Clone)]
pub struct Setup {
    pub prog: Option<Str>,
    pub usage: Option<Str>,
    pub description: Option<Str>,
    pub epilog: Option<Str>,
    pub formatter_class: Layout,
    pub add_help: bool,
    pub allow_abbrev: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Setup {
            prog: None,
            usage: None,
            description: None,
            epilog: None,
            formatter_class: Layout::Plain,
            add_help: true,
            allow_abbrev: true,
        }
    }
}

/// What one `add_argument(...)` was given
#[derive(Clone)]
pub struct ArgSpec {
    pub flags: Vec<Str>,
    pub dest: Option<Str>,
    pub action: Action,
    pub nargs: Option<Nargs>,
    pub constant: Option<Value>,
    pub default: Option<Value>,
    pub kind: Option<(&'static str, Convert)>,
    pub choices: Option<Vec<Value>>,
    pub required: Option<bool>,
    pub help: Option<Str>,
    pub hidden: bool,
    pub metavar: Option<Str>,
    pub version: Option<Str>,
    pub commands: Option<Commands>,
}

impl Default for ArgSpec {
    fn default() -> Self {
        ArgSpec {
            flags: Vec::new(),
            dest: None,
            action: Action::Store,
            nargs: None,
            constant: None,
            default: None,
            kind: None,
            choices: None,
            required: None,
            help: None,
            hidden: false,
            metavar: None,
            version: None,
            commands: None,
        }
    }
}

struct Entry {
    /// none for a positional argument
    flags: Vec<String>,
    dest: String,
    action: Action,
    nargs: Nargs,
    constant: Value,
    default: Value,
    kind: Option<(&'static str, Convert)>,
    choices: Option<Vec<Value>>,
    required: bool,
    help: String,
    hidden: bool,
    metavar: Option<String>,
    version: String,
    commands: Option<Commands>,
}

impl Entry {
    fn choices(&self) -> Option<Vec<Value>> {
        match &self.commands {
            Some(commands) => Some(commands.0.borrow().parsers.iter().map(|(name, _)| Value::Str(Str::from(name.as_str()))).collect()),
            None => self.choices.clone(),
        }
    }
    /// Not among what was parsed: a command that no `dest` was asked for
    fn unnamed(&self) -> bool {
        self.commands.is_some() && self.dest.is_empty()
    }
}

/// What `add_subparsers` gives: the commands, each with a parser of its own
#[derive(Clone)]
pub struct Commands(Rc<std::cell::RefCell<CommandList>>);
struct CommandList {
    prefix: String,
    /// Its `metavar` or `dest`, for what is said when something is wrong
    called: Option<String>,
    title: Option<(String, Option<String>)>,
    parsers: Vec<(String, ArgParser)>,
    /// The lines of the help: for those that were given one
    told: Vec<Rc<Entry>>,
}

impl Commands {
    /// `add_parser`
    pub fn add(&self, name: Str, aliases: Vec<Str>, help: Option<Str>, mut setup: Setup) -> Res<ArgParser> {
        let taken = |name: &str| self.0.borrow().parsers.iter().any(|(have, _)| have == name);
        if taken(&name) {
            return Err(self.wrong(&format!("conflicting subparser: {name}")));
        }
        if let Some(alias) = aliases.iter().find(|alias| taken(alias)) {
            return Err(self.wrong(&format!("conflicting subparser alias: {alias}")));
        }
        if setup.prog.is_none() {
            setup.prog = Some(Str::from(format!("{} {name}", self.0.borrow().prefix)));
        }
        let parser = ArgParser::new(setup);
        let mut list = self.0.borrow_mut();
        if let Some(help) = help {
            let others = aliases.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ");
            let shown = if others.is_empty() { name.to_string() } else { format!("{name} ({others})") };
            let spec = ArgSpec { flags: vec![name.clone()], help: Some(help), metavar: Some(Str::from(shown)), ..ArgSpec::default() };
            list.told.push(Rc::new(entry_of(spec)));
        }
        for name in std::iter::once(&name).chain(&aliases) {
            list.parsers.push((name.to_string(), parser.clone()));
        }
        Ok(parser)
    }
    fn wrong(&self, message: &str) -> Exc {
        let list = self.0.borrow();
        let names = || format!("{{{}}}", list.parsers.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(","));
        Exc::new("ArgumentError", &format!("argument {}: {message}", list.called.clone().unwrap_or_else(names)))
    }
    fn told(&self) -> Vec<Rc<Entry>> {
        self.0.borrow().told.clone()
    }
    fn titled(&self) -> bool {
        self.0.borrow().title.is_some()
    }
}

/// Why parsing stopped: a message for the person, or an exception
enum Stop {
    Usage(String),
    Raise(Exc),
}

impl From<Exc> for Stop {
    fn from(exc: Exc) -> Stop {
        Stop::Raise(exc)
    }
}

/// An option found on the command line: which argument it is, how it was
/// written, the `=` before an attached value, and that value
#[derive(Clone)]
struct Found {
    entry: Option<usize>,
    flag: String,
    sep: Option<String>,
    explicit: Option<String>,
}

struct Parser {
    setup: Setup,
    entries: Vec<Rc<Entry>>,
    /// From `set_defaults`
    defaults: Vec<(Str, Value)>,
}

#[derive(Clone)]
pub struct ArgParser(Rc<std::cell::RefCell<Parser>>);

#[derive(Clone)]
pub struct Namespace(Dict<Value, Value>);

fn quoted(text: &str) -> String {
    Str::from(text).repr()
}

/// Where a command leaves the strings its parser had no use for
const LEFT_OVER: &str = "_unrecognized_args";

fn leave(code: i64) -> Exc {
    Exc::with_args("SystemExit", vec![Value::Int(code)])
}

impl ArgParser {
    pub fn new(setup: Setup) -> Self {
        let add_help = setup.add_help;
        let parser = ArgParser(Rc::new(std::cell::RefCell::new(Parser { setup, entries: Vec::new(), defaults: Vec::new() })));
        if add_help {
            parser.add_argument(ArgSpec {
                flags: vec![Str::from("-h"), Str::from("--help")],
                action: Action::Help,
                help: Some(Str::from("show this help message and exit")),
                ..ArgSpec::default()
            });
        }
        parser
    }

    pub fn add_argument(&self, spec: ArgSpec) {
        let mut entry = entry_of(spec.clone());
        if spec.default.is_none() {
            let set = self.0.borrow().defaults.iter().find(|(name, _)| **name == *entry.dest).map(|(_, value)| value.clone());
            entry.default = set.unwrap_or(entry.default);
        }
        self.0.borrow_mut().entries.push(Rc::new(entry));
    }

    pub fn set_defaults(&self, given: Vec<(Str, Value)>) {
        let mut parser = self.0.borrow_mut();
        for (name, value) in given {
            for entry in parser.entries.iter_mut().filter(|e| *e.dest == *name) {
                if let Some(entry) = Rc::get_mut(entry) {
                    entry.default = value.clone();
                }
            }
            parser.defaults.retain(|(have, _)| *have != name);
            parser.defaults.push((name, value));
        }
    }

    /// `add_subparsers`
    pub fn commands(&self, mut spec: ArgSpec, title: Option<(Str, Option<Str>)>, prog: Option<Str>) -> Res<Commands> {
        if self.entries().iter().any(|e| e.commands.is_some()) {
            return Err(Exc::new("ArgumentError", "cannot have multiple subparser arguments"));
        }
        let usual = || match &self.0.borrow().setup.usage {
            Some(usage) => usage.replace("%(prog)s", &self.prog()).replace("%%", "%"),
            None => std::iter::once(self.prog()).chain(self.entries().iter().filter(|e| e.flags.is_empty()).map(|e| args_text(e))).collect::<Vec<_>>().join(" "),
        };
        let prefix = prog.map_or_else(usual, |p| p.to_string());
        let title = title.map(|(title, more)| (title.to_string(), more.map(|m| m.to_string())));
        let called = spec.metavar.as_ref().or(spec.dest.as_ref()).map(|name| name.to_string());
        let made = Commands(Rc::new(std::cell::RefCell::new(CommandList { prefix, called, title, parsers: Vec::new(), told: Vec::new() })));
        spec.action = Action::Command;
        spec.commands = Some(made.clone());
        self.add_argument(spec);
        Ok(made)
    }

    pub fn parse_args(&self, argv: Option<List<Str>>) -> Res<Namespace> {
        let raw: Vec<String> = match argv {
            Some(list) => list.iter().map(|s| s.to_string()).collect(),
            None => std::env::args().skip(1).collect(),
        };
        match self.parse(&raw) {
            Ok(found) => {
                // keyed as `vars()` shows them, so that it is this same dict
                let held = Dict::<Value, Value>::new(Vec::new());
                for (name, value) in found.items() {
                    held.put(Value::Str(name), value);
                }
                Ok(Namespace(held))
            }
            Err(Stop::Usage(message)) => Err(self.error(Str::from(message))),
            Err(Stop::Raise(exc)) => Err(exc),
        }
    }

    /// `parser.error(message)`: what to raise, once it has been said
    pub fn error(&self, message: Str) -> Exc {
        print_err(&self.format_usage());
        print_err(&format!("{}: error: {}\n", self.prog(), message));
        leave(2)
    }

    pub fn exit(&self, status: i64, message: Option<Str>) -> Exc {
        if let Some(message) = message {
            print_err(&message);
        }
        Exc::with_args("SystemExit", vec![Value::Int(status)])
    }

    pub fn print_help(&self) -> Res<()> {
        print(&self.format_help()?);
        Ok(())
    }

    pub fn print_usage(&self) {
        print(&self.format_usage());
    }

    fn prog(&self) -> String {
        if let Some(prog) = &self.0.borrow().setup.prog {
            return prog.to_string();
        }
        let name = std::env::args().next().unwrap_or_default();
        name.rsplit(['/', '\\']).next().unwrap_or_default().to_string()
    }

    fn entries(&self) -> Vec<Rc<Entry>> {
        self.0.borrow().entries.clone()
    }

    // ------------------------------------------------------- parsing ----

    fn parse(&self, args: &[String]) -> Result<Dict<Str, Value>, Stop> {
        let (out, extras) = self.parse_known(args)?;
        if !extras.is_empty() {
            return Err(Stop::Usage(format!("unrecognized arguments: {}", extras.join(" "))));
        }
        Ok(out)
    }

    /// What was parsed, and the strings nothing here is for
    fn parse_known(&self, args: &[String]) -> Result<(Dict<Str, Value>, Vec<String>), Stop> {
        let entries = self.entries();
        let out = Dict::<Str, Value>::new(Vec::new());
        for e in &entries {
            let dest = Str::from(e.dest.as_str());
            if !matches!(e.action, Action::Help | Action::Version) && !e.unnamed() && out.get(&dest).is_none() {
                out.put(dest, e.default.clone());
            }
        }

        for (name, value) in self.0.borrow().defaults.iter() {
            if !out.has(name) {
                out.put(name.clone(), value.clone());
            }
        }

        // which strings are options
        let mut pattern = Vec::new();
        let mut options: std::collections::BTreeMap<usize, Vec<Found>> = std::collections::BTreeMap::new();
        let mut i = 0;
        while i < args.len() {
            if args[i] == "--" {
                pattern.push(b'-');
                pattern.resize(args.len(), b'A');
                break;
            }
            match self.optional(&entries, &args[i]) {
                Some(found) => {
                    options.insert(i, found);
                    pattern.push(b'O');
                }
                None => pattern.push(b'A'),
            }
            i += 1;
        }

        let mut positionals: Vec<usize> = (0..entries.len()).filter(|&i| entries[i].flags.is_empty()).collect();
        let mut seen = vec![false; entries.len()];
        let mut extras: Vec<String> = Vec::new();
        let mut start = 0;
        let last = options.keys().next_back().copied();
        while let Some(last) = last.filter(|&last| start <= last) {
            let next = options.range(start..).next().map_or(last, |(&k, _)| k);
            if start != next {
                let end = self.positionals(&entries, args, &pattern, start, &mut positionals, &mut seen, &out)?;
                if end > start {
                    start = end;
                    continue;
                }
            }
            if !options.contains_key(&start) {
                extras.extend_from_slice(&args[start..next]);
                start = next;
            }
            start = self.option(&entries, args, &pattern, &options, start, &mut seen, &mut extras, &out)?;
        }
        let stop = self.positionals(&entries, args, &pattern, start, &mut positionals, &mut seen, &out)?;
        extras.extend_from_slice(&args[stop.min(args.len())..]);

        let mut missing = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            if seen[i] {
                continue;
            }
            if e.required {
                missing.push(name_of(e));
            } else if let Value::Str(text) = &e.default {
                let dest = Str::from(e.dest.as_str());
                if out.get(&dest).is_some_and(|v| v.py_eq(&e.default)) {
                    out.put(dest, value_of(e, text)?);
                }
            }
        }
        if !missing.is_empty() {
            return Err(Stop::Usage(format!("the following arguments are required: {}", missing.join(", "))));
        }
        let more = Str::from(LEFT_OVER);
        if let Some(Value::List(left)) = out.get(&more) {
            extras.extend(left.iter().map(|one| one.py_str()));
            out.delete(&more)?;
        }
        Ok((out, extras))
    }

    /// What this string may be as an option, or `None` for a plain value
    fn optional(&self, entries: &[Rc<Entry>], arg: &str) -> Option<Vec<Found>> {
        let exact = |flag: &str| entries.iter().position(|e| e.flags.iter().any(|f| f == flag));
        let found = |entry, flag: &str, sep: Option<&str>, explicit: Option<&str>| Found {
            entry,
            flag: flag.to_string(),
            sep: sep.map(str::to_string),
            explicit: explicit.map(str::to_string),
        };
        if !arg.starts_with('-') {
            return None;
        }
        if let Some(i) = exact(arg) {
            return Some(vec![found(Some(i), arg, None, None)]);
        }
        if arg.chars().count() == 1 {
            return None;
        }
        let (prefix, attached) = match arg.split_once('=') {
            Some((prefix, value)) => (prefix, Some(value)),
            None => (arg, None),
        };
        let sep = attached.map(|_| "=");
        if let (Some(i), Some(_)) = (exact(prefix), attached) {
            return Some(vec![found(Some(i), prefix, sep, attached)]);
        }
        let allow_abbrev = self.0.borrow().setup.allow_abbrev;
        let mut all = Vec::new();
        let flags = entries.iter().enumerate().flat_map(|(i, e)| e.flags.iter().map(move |f| (i, f)));
        if arg.starts_with("--") {
            if allow_abbrev {
                all.extend(flags.filter(|(_, f)| f.starts_with(prefix)).map(|(i, f)| found(Some(i), f, sep, attached)));
            }
        } else {
            let cut = arg.char_indices().nth(2).map_or(arg.len(), |(at, _)| at);
            let (short, rest) = arg.split_at(cut);
            for (i, f) in flags {
                if f == short {
                    all.push(found(Some(i), f, Some(""), Some(rest)));
                } else if allow_abbrev && f.starts_with(prefix) {
                    all.push(found(Some(i), f, sep, attached));
                }
            }
        }
        if !all.is_empty() {
            return Some(all);
        }
        let negative = entries.iter().any(|e| e.flags.iter().any(|f| is_negative_number(f)));
        if (is_negative_number(arg) && !negative) || arg.contains(' ') {
            return None;
        }
        Some(vec![found(None, arg, None, None)])
    }

    #[allow(clippy::too_many_arguments)]
    fn option(
        &self,
        entries: &[Rc<Entry>],
        args: &[String],
        pattern: &[u8],
        options: &std::collections::BTreeMap<usize, Vec<Found>>,
        start: usize,
        seen: &mut [bool],
        extras: &mut Vec<String>,
        out: &Dict<Str, Value>,
    ) -> Result<usize, Stop> {
        let tuples = &options[&start];
        if tuples.len() > 1 {
            let all: Vec<&str> = tuples.iter().map(|t| t.flag.as_str()).collect();
            return Err(Stop::Usage(format!("ambiguous option: {} could match {}", args[start], all.join(", "))));
        }
        let Found { mut entry, mut flag, mut sep, mut explicit } = tuples[0].clone();
        let mut taken: Vec<(usize, Vec<String>)> = Vec::new();
        let stop = loop {
            let Some(at) = entry else {
                extras.push(args[start].clone());
                return Ok(start + 1);
            };
            let e = &entries[at];
            let complaint = |text: String| Stop::Usage(format!("argument {}: {text}", name_of(e)));
            let Some(value) = explicit.clone() else {
                let from = start + 1;
                let count = how_many(e.nargs, &pattern[from.min(pattern.len())..]).map_err(complaint)?;
                taken.push((at, args[from..from + count].to_vec()));
                break from + count;
            };
            let count = how_many(e.nargs, b"A").map_err(complaint)?;
            let single = !flag.starts_with("--");
            if count == 0 && single && !value.is_empty() {
                if sep.as_deref() == Some("=") || value.starts_with('-') {
                    return Err(complaint(format!("ignored explicit argument {}", quoted(&value))));
                }
                taken.push((at, Vec::new()));
                let first = value.chars().next().unwrap_or(' ');
                let next = format!("-{first}");
                match entries.iter().position(|e| e.flags.contains(&next)) {
                    Some(i) => {
                        entry = Some(i);
                        flag = next;
                        let rest = &value[first.len_utf8()..];
                        (sep, explicit) = match rest.strip_prefix('=') {
                            _ if rest.is_empty() => (None, None),
                            Some(rest) => (Some("=".to_string()), Some(rest.to_string())),
                            None => (Some(String::new()), Some(rest.to_string())),
                        };
                    }
                    None => {
                        extras.push(format!("-{value}"));
                        break start + 1;
                    }
                }
            } else if count == 1 {
                taken.push((at, vec![value]));
                break start + 1;
            } else {
                return Err(complaint(format!("ignored explicit argument {}", quoted(&value))));
            }
        };
        for (at, strings) in taken {
            self.take(entries, at, &strings, seen, out)?;
        }
        Ok(stop)
    }

    #[allow(clippy::too_many_arguments)]
    fn positionals(
        &self,
        entries: &[Rc<Entry>],
        args: &[String],
        pattern: &[u8],
        mut start: usize,
        left: &mut Vec<usize>,
        seen: &mut [bool],
        out: &Dict<Str, Value>,
    ) -> Result<usize, Stop> {
        let rest = &pattern[start.min(pattern.len())..];
        let wanted: Vec<Nargs> = left.iter().map(|&i| entries[i].nargs).collect();
        let mut counts = Vec::new();
        for n in (1..=wanted.len()).rev() {
            if let Some(mut found) = match_groups(&wanted[..n], rest) {
                let end: usize = found.iter().sum();
                if rest.get(end) == Some(&b'O') {
                    while found.last() == Some(&0) {
                        found.pop();
                    }
                }
                counts = found;
                break;
            }
        }
        for (&at, &count) in left.iter().zip(&counts) {
            let mut strings = args[start.min(args.len())..(start + count).min(args.len())].to_vec();
            let marked = &pattern[start.min(pattern.len())..(start + count).min(pattern.len())];
            if if entries[at].commands.is_some() { marked.first() == Some(&b'-') } else { marked.contains(&b'-') } {
                if let Some(i) = strings.iter().position(|s| s == "--") {
                    strings.remove(i);
                }
            }
            start += count;
            self.take(entries, at, &strings, seen, out)?;
        }
        left.drain(..counts.len());
        Ok(start)
    }

    fn take(&self, entries: &[Rc<Entry>], at: usize, strings: &[String], seen: &mut [bool], out: &Dict<Str, Value>) -> Result<(), Stop> {
        let e = &entries[at];
        seen[at] = true;
        let dest = Str::from(e.dest.as_str());
        match e.action {
            Action::Store => out.put(dest, values_of(e, strings)?),
            Action::Append => {
                let value = values_of(e, strings)?;
                let mut items: Vec<Value> = match out.get(&dest) {
                    Some(Value::None) | None => Vec::new(),
                    Some(before) => before.iter()?.collect(),
                };
                items.push(value);
                out.put(dest, List::new(items).into_value());
            }
            Action::StoreTrue | Action::StoreFalse | Action::StoreConst => out.put(dest, e.constant.clone()),
            Action::Count => {
                let before = out.get(&dest).and_then(|v| v.whole()).unwrap_or(0);
                out.put(dest, Value::Int(before + 1));
            }
            Action::Command => self.command(e, strings, out)?,
            Action::Help => {
                self.print_help()?;
                return Err(Stop::Raise(leave(0)));
            }
            Action::Version => {
                let text = self.filled(&e.version)?;
                let layout = self.0.borrow().setup.formatter_class;
                print(&finish(text_block(&text, layout, width())));
                return Err(Stop::Raise(leave(0)));
            }
        }
        Ok(())
    }

    /// Hand the strings after a command to the parser of that command
    fn command(&self, e: &Entry, strings: &[String], out: &Dict<Str, Value>) -> Result<(), Stop> {
        let (Some(commands), Some((name, rest))) = (&e.commands, strings.split_first()) else { return Ok(()) };
        let said = Value::Str(Str::from(name.as_str()));
        check(e, &said)?;
        if !e.unnamed() {
            out.put(Str::from(e.dest.as_str()), said);
        }
        let found = commands.0.borrow().parsers.iter().find(|(have, _)| have == name).map(|(_, parser)| parser.clone());
        let Some(parser) = found else { return Ok(()) };
        let (inner, left) = match parser.parse_known(rest) {
            Err(Stop::Usage(message)) => return Err(Stop::Raise(parser.error(Str::from(message)))),
            other => other?,
        };
        for (name, value) in inner.items() {
            out.put(name, value);
        }
        if !left.is_empty() {
            out.put(Str::from(LEFT_OVER), List::new(left.iter().map(|one| Value::Str(Str::from(one.as_str()))).collect()).into_value());
        }
        Ok(())
    }

    // ---------------------------------------------------- usage, help ----

    /// `%(prog)s` in a text written for the help
    fn filled(&self, text: &str) -> Res<String> {
        if !text.contains("%(prog)") {
            return Ok(text.to_string());
        }
        let map = Dict::new(vec![(Value::Str(Str::from("prog")), Value::Str(Str::from(self.prog())))]);
        Ok(modulo_text(text, &Value::Dict(map))?.to_string())
    }

    fn usage_block(&self) -> String {
        let prog = self.prog();
        let width = width();
        let prefix = "usage: ";
        if let Some(usage) = &self.0.borrow().setup.usage {
            return format!("{prefix}{}\n\n", usage.replace("%(prog)s", &prog).replace("%%", "%"));
        }
        let entries = self.entries();
        let part = |e: &Rc<Entry>| {
            if e.flags.is_empty() {
                return args_text(e);
            }
            let text = match e.nargs {
                Nargs::Flag => e.flags[0].clone(),
                _ => format!("{} {}", e.flags[0], args_text(e)),
            };
            // an empty `metavar` leaves nothing after the space
            let text = text.trim_end();
            if e.required { text.to_string() } else { format!("[{text}]") }
        };
        let join = |positional: bool| {
            let parts: Vec<String> = entries.iter().filter(|e| !e.hidden && e.flags.is_empty() == positional).map(part).collect();
            parts.join(" ")
        };
        let (options, positionals) = (join(false), join(true));
        let parts = [prog.as_str(), &options, &positionals];
        let mut usage = parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(" ");
        if length(prefix) + length(&usage) > width {
            let (options, positionals) = (usage_parts(&options), usage_parts(&positionals));
            let lines = if 4 * (length(prefix) + length(&prog)) <= 3 * width {
                let indent = length(prefix) + length(&prog) + 1;
                let first = |parts: &[String]| {
                    let mut all = vec![prog.clone()];
                    all.extend_from_slice(parts);
                    usage_lines(&all, indent, Some(length(prefix)), width)
                };
                if !options.is_empty() {
                    let mut lines = first(&options);
                    lines.extend(usage_lines(&positionals, indent, None, width));
                    lines
                } else if !positionals.is_empty() {
                    first(&positionals)
                } else {
                    vec![prog.clone()]
                }
            } else {
                let indent = length(prefix);
                let both: Vec<String> = options.iter().chain(&positionals).cloned().collect();
                let mut lines = usage_lines(&both, indent, None, width);
                if lines.len() > 1 {
                    lines = usage_lines(&options, indent, None, width);
                    lines.extend(usage_lines(&positionals, indent, None, width));
                }
                lines.insert(0, prog.clone());
                lines
            };
            usage = lines.join("\n");
        }
        format!("{prefix}{usage}\n\n")
    }

    pub fn format_usage(&self) -> Str {
        Str::from(finish(self.usage_block()))
    }

    pub fn format_help(&self) -> Res<Str> {
        let setup = self.0.borrow().setup.clone();
        let layout = setup.formatter_class;
        let entries = self.entries();
        let width = width();
        let max_help = 24.min(width.saturating_sub(20).max(4));
        let under = entries.iter().filter_map(|e| e.commands.as_ref()).flat_map(Commands::told).map(|e| length(&invocation(&e)) + 4);
        let longest = entries.iter().filter(|e| !e.hidden).map(|e| length(&invocation(e)) + 2).chain(under).max().unwrap_or(0);
        let help_position = (longest + 2).min(max_help);
        let help_width = width.saturating_sub(help_position).max(11);

        let mut out = self.usage_block();
        if let Some(text) = &setup.description {
            out.push_str(&text_block(&self.filled(text)?, layout, width));
        }
        for (title, positional) in [("positional arguments", true), ("options", false)] {
            let mut items = String::new();
            for e in entries.iter().filter(|e| !e.hidden && e.flags.is_empty() == positional && !e.commands.as_ref().is_some_and(Commands::titled)) {
                self.help_item(e, 2, (help_position, help_width), layout, &mut items)?;
            }
            if !items.is_empty() {
                out.push_str(&format!("\n{title}:\n{items}\n"));
            }
        }
        for e in &entries {
            let Some((title, about)) = e.commands.as_ref().and_then(|c| c.0.borrow().title.clone()) else { continue };
            out.push_str(&format!("\n{title}:\n"));
            if let Some(about) = about {
                for line in text_block(&self.filled(&about)?, layout, width.saturating_sub(2).max(11)).lines() {
                    out.push_str(&if line.is_empty() { "\n".to_string() } else { format!("  {line}\n") });
                }
            }
            self.help_item(e, 2, (help_position, help_width), layout, &mut out)?;
            out.push('\n');
        }
        if let Some(text) = &setup.epilog {
            out.push_str(&text_block(&self.filled(text)?, layout, width));
        }
        Ok(Str::from(finish(out)))
    }

    /// One argument in the help, and the commands that go under it
    fn help_item(&self, e: &Entry, indent: usize, (help_position, help_width): (usize, usize), layout: Layout, items: &mut String) -> Res<()> {
        let (margin, action_width) = (" ".repeat(indent), help_position.saturating_sub(indent + 2));
        let inv = invocation(e);
        let mut indent_first = help_position;
        if e.help.is_empty() {
            items.push_str(&format!("{margin}{inv}\n"));
        } else if length(&inv) <= action_width {
            items.push_str(&format!("{margin}{inv:<action_width$}  "));
            indent_first = 0;
        } else {
            items.push_str(&format!("{margin}{inv}\n"));
        }
        if !e.help.trim().is_empty() {
            let text = self.help_text(e, layout)?;
            let lines = if layout == Layout::RawText {
                text.lines().map(str::to_string).collect()
            } else {
                wrap(&collapse(&text), help_width)
            };
            for (n, line) in lines.iter().enumerate() {
                let indent = if n == 0 { indent_first } else { help_position };
                items.push_str(&format!("{:indent$}{line}\n", ""));
            }
        } else if !e.help.is_empty() && !items.ends_with('\n') {
            items.push('\n');
        }
        for under in e.commands.iter().flat_map(Commands::told) {
            self.help_item(&under, indent + 2, (help_position, help_width), layout, items)?;
        }
        Ok(())
    }

    /// The help of one argument, with `%(default)s` and the like filled in
    fn help_text(&self, e: &Entry, layout: Layout) -> Res<String> {
        let mut help = e.help.clone();
        let defaulting = !e.flags.is_empty() || matches!(e.nargs, Nargs::Optional | Nargs::ZeroOrMore);
        if layout == Layout::ShowDefaults && defaulting && !help.contains("%(default)") && !matches!(e.action, Action::Help | Action::Version) {
            help.push_str(" (default: %(default)s)");
        }
        if !help.contains('%') {
            return Ok(help);
        }
        let text = |t: &str| Value::Str(Str::from(t));
        let or_none = |found: Option<Value>| found.unwrap_or(Value::None);
        let choices = e.choices().map(|all| text(&all.iter().map(|c| c.py_str()).collect::<Vec<_>>().join(", ")));
        let flags = List::new(e.flags.iter().map(|f| text(f)).collect()).into_value();
        let nargs = match e.nargs {
            Nargs::Flag => Value::Int(0),
            Nargs::Single => Value::None,
            Nargs::Optional => text("?"),
            Nargs::ZeroOrMore => text("*"),
            Nargs::OneOrMore => text("+"),
            Nargs::Exactly(n) => Value::Int(n as i64),
            Nargs::Command => text("A..."),
        };
        let params = vec![
            ("prog", text(&self.prog())),
            ("option_strings", flags),
            ("dest", text(&e.dest)),
            ("nargs", nargs),
            ("const", e.constant.clone()),
            ("default", e.default.clone()),
            ("type", or_none(e.kind.as_ref().map(|(name, _)| text(name)))),
            ("choices", or_none(choices)),
            ("required", Value::Bool(e.required)),
            ("help", text(&e.help)),
            ("metavar", or_none(e.metavar.as_deref().map(text))),
        ];
        let map = Dict::new(params.into_iter().map(|(k, v)| (text(k), v)).collect());
        Ok(modulo_text(&help, &Value::Dict(map))?.to_string())
    }
}

fn length(text: &str) -> usize {
    text.chars().count()
}

/// The width help is laid out in: `COLUMNS`, or 80, less two
fn width() -> usize {
    let columns = std::env::var("COLUMNS").ok().and_then(|c| c.trim().parse::<usize>().ok()).filter(|&c| c > 0);
    columns.unwrap_or(80).saturating_sub(2)
}

fn is_negative_number(text: &str) -> bool {
    let Some(rest) = text.strip_prefix('-') else { return false };
    let digits = |s: &str| s.chars().all(|c| c.is_numeric());
    match rest.split_once('.') {
        Some((a, b)) => digits(a) && !b.is_empty() && digits(b),
        None => !rest.is_empty() && digits(rest),
    }
}

/// What an argument is called in messages
/// What one `add_argument` adds
fn entry_of(spec: ArgSpec) -> Entry {
    let flags: Vec<String> = spec.flags.iter().map(|s| s.to_string()).collect();
    let positional = flags.is_empty() || (flags.len() == 1 && !flags[0].starts_with('-'));
    let dest = match &spec.dest {
        Some(dest) => dest.to_string(),
        None if positional => flags.first().cloned().unwrap_or_default(),
        None => {
            let pick = flags.iter().find(|f| f.starts_with("--")).or_else(|| flags.first());
            pick.map(|f| f.trim_start_matches('-').replace('-', "_")).unwrap_or_default()
        }
    };
    let nargs = match spec.action {
        Action::Store | Action::Append => spec.nargs.unwrap_or(Nargs::Single),
        Action::Command => Nargs::Command,
        _ => Nargs::Flag,
    };
    let (constant, default) = match spec.action {
        Action::StoreTrue => (Value::Bool(true), spec.default.clone().unwrap_or(Value::Bool(false))),
        Action::StoreFalse => (Value::Bool(false), spec.default.clone().unwrap_or(Value::Bool(true))),
        _ => (spec.constant.clone().unwrap_or(Value::None), spec.default.clone().unwrap_or(Value::None)),
    };
    let required = if positional && spec.commands.is_none() {
        !matches!(nargs, Nargs::Optional | Nargs::ZeroOrMore)
    } else {
        spec.required.unwrap_or(false)
    };
    let help = match (&spec.help, spec.action) {
        (Some(help), _) => help.to_string(),
        (None, Action::Version) => "show program's version number and exit".to_string(),
        (None, _) => String::new(),
    };
    Entry {
        flags: if positional { Vec::new() } else { flags },
        dest,
        action: spec.action,
        nargs,
        constant,
        default,
        kind: spec.kind,
        choices: spec.choices,
        required,
        help,
        hidden: spec.hidden,
        metavar: spec.metavar.map(|m| m.to_string()),
        version: spec.version.map(|v| v.to_string()).unwrap_or_default(),
        commands: spec.commands,
    }
}

fn name_of(e: &Entry) -> String {
    if !e.flags.is_empty() {
        e.flags.join("/")
    } else {
        e.metavar.clone().unwrap_or_else(|| if e.unnamed() { metavar(e) } else { e.dest.clone() })
    }
}

fn metavar(e: &Entry) -> String {
    if let Some(name) = &e.metavar {
        name.clone()
    } else if let Some(all) = e.choices() {
        format!("{{{}}}", all.iter().map(|c| c.py_str()).collect::<Vec<_>>().join(","))
    } else if e.flags.is_empty() {
        e.dest.clone()
    } else {
        e.dest.to_uppercase()
    }
}

/// How the values of an argument are shown: `X`, `[X ...]` and the like
fn args_text(e: &Entry) -> String {
    let m = metavar(e);
    match e.nargs {
        Nargs::Flag => String::new(),
        Nargs::Single => m,
        Nargs::Optional => format!("[{m}]"),
        Nargs::ZeroOrMore => format!("[{m} ...]"),
        Nargs::OneOrMore => format!("{m} [{m} ...]"),
        Nargs::Exactly(n) => vec![m; n].join(" "),
        Nargs::Command => format!("{m} ..."),
    }
}

fn invocation(e: &Entry) -> String {
    if e.flags.is_empty() {
        return metavar(e);
    }
    if e.nargs == Nargs::Flag {
        return e.flags.join(", ");
    }
    let args = args_text(e);
    e.flags.iter().map(|f| format!("{f} {args}")).collect::<Vec<_>>().join(", ")
}

fn value_of(e: &Entry, text: &str) -> Result<Value, Stop> {
    let Some((name, convert)) = &e.kind else { return Ok(Value::Str(Str::from(text))) };
    convert(Str::from(text)).map_err(|exc| {
        if exc.is("ArgumentTypeError") {
            Stop::Usage(format!("argument {}: {}", name_of(e), exc.py_str()))
        } else if exc.is("ValueError") || exc.is("TypeError") {
            Stop::Usage(format!("argument {}: invalid {name} value: {}", name_of(e), quoted(text)))
        } else {
            Stop::Raise(exc)
        }
    })
}

fn check(e: &Entry, value: &Value) -> Result<(), Stop> {
    let Some(all) = e.choices() else { return Ok(()) };
    if all.iter().any(|c| c.py_eq(value)) {
        return Ok(());
    }
    let shown: Vec<String> = all.iter().map(|c| c.py_str()).collect();
    let text = format!("argument {}: invalid choice: {} (choose from {})", name_of(e), quoted(&value.py_str()), shown.join(", "));
    Err(Stop::Usage(text))
}

/// The value an argument gets from the strings it took
fn values_of(e: &Entry, strings: &[String]) -> Result<Value, Stop> {
    let one = |text: &str| -> Result<Value, Stop> {
        let value = value_of(e, text)?;
        check(e, &value)?;
        Ok(value)
    };
    if strings.is_empty() && e.nargs == Nargs::Optional {
        let value = if e.flags.is_empty() { &e.default } else { &e.constant };
        return match value {
            Value::Str(text) => one(text),
            other => Ok(other.clone()),
        };
    }
    if strings.is_empty() && e.nargs == Nargs::ZeroOrMore && e.flags.is_empty() && !matches!(e.default, Value::None) {
        check(e, &e.default)?;
        return Ok(e.default.clone());
    }
    if strings.len() == 1 && matches!(e.nargs, Nargs::Single | Nargs::Optional) {
        return one(&strings[0]);
    }
    let mut all = Vec::new();
    for text in strings {
        all.push(value_of(e, text)?);
    }
    for value in &all {
        check(e, value)?;
    }
    Ok(List::new(all).into_value())
}

/// How many of the strings after an option are its values
fn how_many(nargs: Nargs, pattern: &[u8]) -> Result<usize, String> {
    let values = pattern.iter().take_while(|&&c| c == b'A').count();
    match nargs {
        Nargs::Flag => Ok(0),
        Nargs::Single if values >= 1 => Ok(1),
        Nargs::Single => Err("expected one argument".to_string()),
        Nargs::Optional => Ok(values.min(1)),
        Nargs::ZeroOrMore => Ok(values),
        Nargs::OneOrMore if values >= 1 => Ok(values),
        Nargs::OneOrMore => Err("expected at least one argument".to_string()),
        // CPython's pattern for a counted option takes option-like strings too
        Nargs::Exactly(n) if pattern.iter().take_while(|&&c| c == b'A' || c == b'O').count() >= n => Ok(n),
        Nargs::Exactly(1) => Err("expected 1 argument".to_string()),
        Nargs::Exactly(n) => Err(format!("expected {n} arguments")),
        // only ever a positional argument
        Nargs::Command => Ok(0),
    }
}

/// Whether a positional argument may take exactly this stretch
fn fits(nargs: Nargs, part: &[u8]) -> bool {
    if nargs == Nargs::Command {
        return part.iter().find(|&&c| c != b'-') == Some(&b'A');
    }
    if part.contains(&b'O') {
        return false;
    }
    let values = part.iter().filter(|&&c| c == b'A').count();
    match nargs {
        Nargs::Flag => values == 0,
        Nargs::Single => values == 1,
        Nargs::Optional => values <= 1,
        Nargs::ZeroOrMore => true,
        Nargs::OneOrMore => values >= 1,
        Nargs::Exactly(n) => values == n,
        Nargs::Command => false,
    }
}

/// Share the strings out among positional arguments, the earlier ones taking
/// as much as they can
fn match_groups(wanted: &[Nargs], pattern: &[u8]) -> Option<Vec<usize>> {
    let Some((first, rest)) = wanted.split_first() else { return Some(Vec::new()) };
    for len in (0..=pattern.len()).rev() {
        if !fits(*first, &pattern[..len]) {
            continue;
        }
        if let Some(mut found) = match_groups(rest, &pattern[len..]) {
            found.insert(0, len);
            return Some(found);
        }
    }
    None
}

/// A usage line cut into the pieces it may be broken between
fn usage_parts(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let closing = |from: usize, close: char| {
        (from + 1..n).filter(|&j| chars[j] == close).find_map(|j| {
            let mut k = j;
            while k + 1 < n && chars[k + 1] == close {
                k += 1;
            }
            (k + 1 == n || chars[k + 1].is_whitespace()).then_some(k + 1)
        })
    };
    let mut parts = Vec::new();
    let mut i = 0;
    while i < n {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        let bracketed = match chars[i] {
            '(' => closing(i, ')'),
            '[' => closing(i, ']'),
            _ => None,
        };
        let end = bracketed.unwrap_or_else(|| (i..n).find(|&j| chars[j].is_whitespace()).unwrap_or(n));
        parts.push(chars[i..end].iter().collect());
        i = end;
    }
    parts
}

fn usage_lines(parts: &[String], indent: usize, prefix: Option<usize>, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line: Vec<&str> = Vec::new();
    let start = prefix.unwrap_or(indent) - 1;
    let mut used = start;
    for part in parts {
        if used + 1 + length(part) > width && !line.is_empty() {
            lines.push(format!("{:indent$}{}", "", line.join(" ")));
            line.clear();
            used = indent - 1;
        }
        line.push(part);
        used += length(part) + 1;
    }
    if !line.is_empty() {
        lines.push(format!("{:indent$}{}", "", line.join(" ")));
    }
    if prefix.is_some() && !lines.is_empty() {
        lines[0] = lines[0][indent..].to_string();
    }
    lines
}

/// Runs of white space as one space, none at the ends
fn collapse(text: &str) -> String {
    text.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// A description or an epilog
fn text_block(text: &str, layout: Layout, width: usize) -> String {
    let filled = if matches!(layout, Layout::RawDescription | Layout::RawText) {
        text.to_string()
    } else {
        wrap(&collapse(text), width.max(11)).join("\n")
    };
    filled + "\n\n"
}

/// What a formatter does with everything it was given
fn finish(mut text: String) -> String {
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    let text = text.trim_matches('\n');
    if text.is_empty() { String::new() } else { format!("{text}\n") }
}

/// The pieces of a word that `textwrap` may break between: after a hyphen
/// inside it, and around a dash written as `--`
fn word_pieces(word: &str, out: &mut Vec<String>) {
    let c: Vec<char> = word.chars().collect();
    let n = c.len();
    let letter = |i: usize| i < n && (c[i].is_alphabetic() || c[i] == '_');
    let word_char = |i: usize| i < n && (c[i].is_alphanumeric() || c[i] == '_');
    let punct = |i: usize| word_char(i) || (i < n && "!\"'&.,?".contains(c[i]));
    let dashes = |from: usize| (from..n).take_while(|&i| c[i] == '-').count();
    let dash = |i: usize| i > 0 && punct(i - 1) && dashes(i) >= 2 && word_char(i + dashes(i));
    let mut start = 0;
    while start < n {
        let end = if dash(start) {
            start + dashes(start)
        } else {
            let mut end = start + 1;
            while end < n {
                let before = end >= 2 && letter(end - 1) && letter(end - 2);
                let between = end >= 3 && letter(end - 1) && c[end - 2] == '-' && letter(end - 3);
                let after = letter(end + 1) && (letter(end + 2) || (end + 2 < n && c[end + 2] == '-' && letter(end + 3)));
                if c[end] == '-' && (before || between) && after {
                    end += 1;
                    break;
                }
                if dash(end) {
                    break;
                }
                end += 1;
            }
            end
        };
        out.push(c[start..end].iter().collect());
        start = end;
    }
}

/// `textwrap.wrap` of a text whose white space is already single spaces
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    for (n, word) in text.split(' ').enumerate() {
        if n > 0 {
            chunks.push(" ".to_string());
        }
        word_pieces(word, &mut chunks);
    }
    chunks.reverse();
    let mut lines = Vec::new();
    while !chunks.is_empty() {
        let mut line: Vec<String> = Vec::new();
        let mut used = 0;
        if !lines.is_empty() && chunks.last().is_some_and(|c| c == " ") {
            chunks.pop();
        }
        while let Some(chunk) = chunks.last() {
            let len = length(chunk);
            if used + len > width {
                break;
            }
            used += len;
            line.extend(chunks.pop());
        }
        if chunks.last().is_some_and(|c| length(c) > width) {
            let chunk: Vec<char> = chunks.pop().unwrap_or_default().chars().collect();
            let space = if width < 1 { 1 } else { width - used };
            let mut end = space;
            if chunk.len() > space {
                if let Some(hyphen) = chunk[..space].iter().rposition(|&c| c == '-') {
                    if hyphen > 0 && chunk[..hyphen].iter().any(|&c| c != '-') {
                        end = hyphen + 1;
                    }
                }
            }
            let end = end.min(chunk.len());
            line.push(chunk[..end].iter().collect());
            chunks.push(chunk[end..].iter().collect());
        }
        if line.last().is_some_and(|c| c == " ") {
            line.pop();
        }
        if !line.is_empty() {
            lines.push(line.concat());
        }
    }
    lines
}

impl Namespace {
    pub fn get(&self, name: &str) -> Res<Value> {
        self.0
            .get(&Value::Str(Str::from(name)))
            .ok_or_else(|| Exc::new("AttributeError", &format!("'Namespace' object has no attribute '{name}'")))
    }
}

impl Py for ArgParser {
    fn repr(&self) -> String { "ArgumentParser()".to_string() }
    fn truthy(&self) -> bool { true }
    fn py_eq(&self, other: &Self) -> bool { Rc::ptr_eq(&self.0, &other.0) }
    fn type_name(&self) -> String { "ArgumentParser".to_string() }
    fn to_value(&self) -> Value { Value::None }
    fn from_value(v: &Value) -> Res<Self> { Err(Exc::new("TypeError", &format!("expected ArgumentParser, got {}", v.type_name()))) }
}

impl Object for Namespace {
    fn class_name(&self) -> &'static str {
        "Namespace"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Namespace"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0 .0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        let named = |k: &str| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_') && !k.starts_with(|c: char| c.is_numeric());
        let mut parts = Vec::new();
        let mut odd = Vec::new();
        for (k, v) in self.0.items() {
            match &k {
                Value::Str(k) if named(k) => parts.push(format!("{k}={}", v.repr())),
                _ => odd.push(format!("{}: {}", k.repr(), v.repr())),
            }
        }
        if !odd.is_empty() {
            parts.push(format!("**{{{}}}", odd.join(", ")));
        }
        format!("Namespace({})", parts.join(", "))
    }
    fn obj_eq(&self, other: &Self) -> bool {
        self.0.py_eq(&other.0)
    }
    fn obj_hash(&self) -> u64 {
        panic!("TypeError: unhashable type: 'Namespace'")
    }
    fn attr(&self, name: &str) -> Res<Value> {
        if name == "__dict__" {
            return Ok(Value::Dict(self.0.clone()));
        }
        self.get(name)
    }
}
