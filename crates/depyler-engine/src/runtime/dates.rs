// `datetime`, and the parts of `time` about the calendar
use super::*;

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAY: i128 = 86_400_000_000;
/// The day number of 1970-01-01, where 0001-01-01 is 1
const EPOCH: i64 = 719_163;

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
fn bad<T>(text: &str) -> Res<T> {
    Err(Exc::new("ValueError", text))
}
fn wrong<T>(text: &str) -> Res<T> {
    Err(Exc::new("TypeError", text))
}
/// To the nearest whole number, halves to the even one
fn nearest(x: f64) -> i128 {
    let low = x.floor();
    let rest = x - low;
    let low = low as i128;
    low + i128::from(rest > 0.5 || rest == 0.5 && low % 2 != 0)
}

/// `datetime.timedelta`, in microseconds
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub struct Delta(i128);

impl Delta {
    fn checked(micros: i128) -> Res<Delta> {
        let days = micros.div_euclid(DAY);
        if days.abs() > 999_999_999 {
            return Err(Exc::new("OverflowError", &format!("days={days}; must have magnitude <= 999999999")));
        }
        Ok(Delta(micros))
    }
    /// From whole numbers and others, each with how many microseconds one is
    pub fn of(whole: &[(i64, i64)], part: &[(f64, i64)]) -> Res<Delta> {
        let mut all: i128 = whole.iter().map(|(n, unit)| i128::from(*n) * i128::from(*unit)).sum();
        let mut rest = 0.0;
        for (x, unit) in part {
            if x.is_nan() {
                return bad("cannot convert float NaN to integer");
            }
            if x.is_infinite() {
                return Err(Exc::new("OverflowError", "cannot convert float infinity to integer"));
            }
            all += x.trunc() as i128 * i128::from(*unit);
            rest += x.fract() * *unit as f64;
        }
        Delta::checked(all + nearest(rest))
    }
    pub fn days(&self) -> i64 {
        self.0.div_euclid(DAY) as i64
    }
    pub fn seconds(&self) -> i64 {
        (self.0.rem_euclid(DAY) / 1_000_000) as i64
    }
    pub fn microseconds(&self) -> i64 {
        (self.0.rem_euclid(1_000_000)) as i64
    }
    pub fn total_seconds(&self) -> f64 {
        self.0 as f64 / 1e6
    }
    pub fn plus(&self, other: &Delta) -> Res<Delta> {
        Delta::checked(self.0 + other.0)
    }
    pub fn minus(&self, other: &Delta) -> Res<Delta> {
        Delta::checked(self.0 - other.0)
    }
    pub fn negated(&self) -> Res<Delta> {
        Delta::checked(-self.0)
    }
    pub fn size(&self) -> Res<Delta> {
        Delta::checked(self.0.abs())
    }
    pub fn times(&self, n: i64) -> Res<Delta> {
        Delta::checked(self.0 * i128::from(n))
    }
    pub fn over(&self, n: i64) -> Res<Delta> {
        if n == 0 {
            return Err(Exc::new("ZeroDivisionError", "integer division or modulo by zero"));
        }
        let n = i128::from(n);
        let (low, rest) = (self.0.div_euclid(n.abs()), self.0.rem_euclid(n.abs()));
        let up = rest * 2 > n.abs() || rest * 2 == n.abs() && low % 2 != 0;
        Delta::checked((low + i128::from(up)) * n.signum())
    }
    pub fn ratio(&self, other: &Delta) -> Res<f64> {
        if other.0 == 0 {
            return Err(Exc::new("ZeroDivisionError", "division by zero"));
        }
        Ok(self.0 as f64 / other.0 as f64)
    }
    /// How often the other fits, rounded down
    pub fn fits(&self, other: &Delta) -> Res<i64> {
        if other.0 == 0 {
            return Err(Exc::new("ZeroDivisionError", "integer division or modulo by zero"));
        }
        let down = self.0.div_euclid(other.0);
        let down = if other.0 < 0 && self.0.rem_euclid(other.0) != 0 { down - 1 } else { down };
        i64::try_from(down).map_err(|_| Exc::new("OverflowError", "the converted program cannot hold so large a number"))
    }
}

impl Object for Delta {
    fn class_name(&self) -> &'static str {
        "timedelta"
    }
    fn qualified_name(&self) -> &'static str {
        "datetime.timedelta"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["timedelta"]
    }
    fn address(&self) -> usize {
        self as *const Delta as usize
    }
    fn obj_repr(&self) -> String {
        let parts = [("days", self.days()), ("seconds", self.seconds()), ("microseconds", self.microseconds())];
        let parts: Vec<String> = parts.iter().filter(|(_, n)| *n != 0).map(|(name, n)| format!("{name}={n}")).collect();
        format!("datetime.timedelta({})", if parts.is_empty() { "0".to_string() } else { parts.join(", ") })
    }
    fn obj_str(&self) -> String {
        let (days, s, us) = (self.days(), self.seconds(), self.microseconds());
        let mut text = if days == 0 { String::new() } else { format!("{days} day{}, ", if days.abs() == 1 { "" } else { "s" }) };
        text.push_str(&format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60));
        if us != 0 {
            text.push_str(&format!(".{us:06}"));
        }
        text
    }
    fn obj_truthy(&self) -> bool {
        self.0 != 0
    }
    fn obj_eq(&self, other: &Delta) -> bool {
        self == other
    }
    fn obj_hash(&self) -> u64 {
        Str::from(self.0.to_string()).py_hash()
    }
    fn obj_cmp(&self, other: &Delta) -> Res<std::cmp::Ordering> {
        Ok(self.0.cmp(&other.0))
    }
    fn attr(&self, name: &str) -> Res<Value> {
        match name {
            "days" => Ok(Value::Int(self.days())),
            "seconds" => Ok(Value::Int(self.seconds())),
            "microseconds" => Ok(Value::Int(self.microseconds())),
            _ => cannot("this attribute of a timedelta of unknown type"),
        }
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        match (name, args.as_slice()) {
            ("total_seconds", []) => Ok(Value::Float(self.total_seconds())),
            _ => cannot("this on a timedelta of unknown type"),
        }
    }
}

/// `datetime.timezone`: a fixed distance from UTC
#[derive(Clone, PartialEq)]
pub struct Zone {
    seconds: i64,
    name: Option<Str>,
    /// What `astimezone()` gives, whose name only the system knows
    system: bool,
}

/// `+05:30`
fn distance(seconds: i64, colon: &str) -> String {
    let n = seconds.abs();
    let mut text = format!("{}{:02}{colon}{:02}", if seconds < 0 { '-' } else { '+' }, n / 3600, n / 60 % 60);
    if n % 60 != 0 {
        text.push_str(&format!("{colon}{:02}", n % 60));
    }
    text
}

impl Zone {
    pub fn utc() -> Zone {
        Zone { seconds: 0, name: None, system: false }
    }
    pub fn new(offset: &Delta, name: Option<Str>) -> Res<Zone> {
        if offset.0.abs() >= DAY {
            let text = format!("offset must be a timedelta strictly between -timedelta(hours=24) and timedelta(hours=24), not {}.", offset.obj_repr());
            return bad(&text);
        }
        if offset.0 % 1_000_000 != 0 {
            cannot("a time zone with parts of a second");
        }
        Ok(Zone { seconds: (offset.0 / 1_000_000) as i64, name, system: false })
    }
    fn label(&self) -> String {
        if self.system {
            cannot("the name of the system's time zone");
        }
        match &self.name {
            Some(name) => name.to_string(),
            None if self.seconds == 0 => "UTC".to_string(),
            None => format!("UTC{}", distance(self.seconds, ":")),
        }
    }
}

impl Object for Zone {
    fn class_name(&self) -> &'static str {
        "timezone"
    }
    fn qualified_name(&self) -> &'static str {
        "datetime.timezone"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["timezone", "tzinfo"]
    }
    fn address(&self) -> usize {
        self as *const Zone as usize
    }
    fn obj_repr(&self) -> String {
        let offset = Delta(i128::from(self.seconds) * 1_000_000).obj_repr();
        match &self.name {
            _ if self.system => cannot("the name of the system's time zone"),
            None if self.seconds == 0 => "datetime.timezone.utc".to_string(),
            None => format!("datetime.timezone({offset})"),
            Some(name) => format!("datetime.timezone({offset}, {})", str_repr(name)),
        }
    }
    fn obj_str(&self) -> String {
        self.label()
    }
    fn obj_eq(&self, other: &Zone) -> bool {
        self.seconds == other.seconds
    }
    fn obj_hash(&self) -> u64 {
        self.seconds.py_hash()
    }
}

/// `datetime.datetime`, and `datetime.date` when `date_only`
#[derive(Clone)]
pub struct DateTime {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    pub microsecond: i64,
    zone: Option<Zone>,
    date_only: bool,
}

impl DateTime {
    pub fn new(year: i64, month: i64, day: i64, clock: [i64; 4], zone: Option<Zone>) -> Res<DateTime> {
        if !(1..=9999).contains(&year) {
            return bad(&format!("year {year} is out of range"));
        }
        if !(1..=12).contains(&month) {
            return bad("month must be in 1..12");
        }
        if !(1..=month_days(year, month)).contains(&day) {
            return bad("day is out of range for month");
        }
        let limits = [("hour", 23), ("minute", 59), ("second", 59), ("microsecond", 999_999)];
        for (value, (name, most)) in clock.iter().zip(limits) {
            if !(0..=most).contains(value) {
                return bad(&format!("{name} must be in 0..{most}"));
            }
        }
        let [hour, minute, second, microsecond] = clock;
        Ok(DateTime { year, month, day, hour, minute, second, microsecond, zone, date_only: false })
    }
    pub fn new_date(year: i64, month: i64, day: i64) -> Res<DateTime> {
        Ok(DateTime::new(year, month, day, [0; 4], None)?.date())
    }
    pub fn lowest() -> DateTime {
        DateTime { year: 1, month: 1, day: 1, hour: 0, minute: 0, second: 0, microsecond: 0, zone: None, date_only: false }
    }
    pub fn highest() -> DateTime {
        DateTime { year: 9999, month: 12, day: 31, hour: 23, minute: 59, second: 59, microsecond: 999_999, zone: None, date_only: false }
    }
    /// The local date and time so many microseconds after 1970 began
    fn at(micros: i128, zone: Option<Zone>) -> Res<DateTime> {
        let days = micros.div_euclid(DAY) + 719_468;
        if !(306..=3_652_364).contains(&days) {
            return Err(Exc::new("OverflowError", "date value out of range"));
        }
        // the calendar repeats every 400 years of 146097 days; they start in March
        let z = days as i64;
        let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let m = (5 * doy + 2) / 153;
        let (day, month) = (doy - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
        let rest = micros.rem_euclid(DAY) as i64;
        let seconds = rest / 1_000_000;
        let clock = [seconds / 3600, seconds / 60 % 60, seconds % 60, rest % 1_000_000];
        DateTime::new(yoe + era * 400 + i64::from(month <= 2), month, day, clock, zone)
    }
    /// Microseconds since 1970 began, by its own clock
    fn reading(&self) -> i128 {
        let seconds = self.hour * 3600 + self.minute * 60 + self.second;
        i128::from(self.toordinal() - EPOCH) * DAY + i128::from(seconds) * 1_000_000 + i128::from(self.microsecond)
    }
    fn moment(&self) -> i128 {
        self.reading() - self.zone.as_ref().map_or(0, |z| i128::from(z.seconds) * 1_000_000)
    }
    fn micros_now() -> i128 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as i128)
    }
    /// What the system's clock shows then
    fn local(micros: i128) -> Res<DateTime> {
        let t = TimeTuple::localtime(micros.div_euclid(1_000_000) as f64)?;
        DateTime::new(t.year, t.mon, t.mday, [t.hour, t.min, t.sec.min(59), micros.rem_euclid(1_000_000) as i64], None)
    }
    fn there(micros: i128, zone: Option<Zone>) -> Res<DateTime> {
        match zone {
            None => DateTime::local(micros),
            Some(zone) => DateTime::at(micros + i128::from(zone.seconds) * 1_000_000, Some(zone)),
        }
    }
    pub fn now(zone: Option<Zone>) -> Res<DateTime> {
        DateTime::there(DateTime::micros_now(), zone)
    }
    pub fn utcnow() -> Res<DateTime> {
        DateTime::at(DateTime::micros_now(), None)
    }
    pub fn today() -> Res<DateTime> {
        Ok(DateTime::now(None)?.date())
    }
    pub fn fromtimestamp(when: f64, zone: Option<Zone>) -> Res<DateTime> {
        if when.is_nan() {
            return bad("cannot convert float NaN to integer");
        }
        if when.is_infinite() {
            return Err(Exc::new("OverflowError", "cannot convert float infinity to integer"));
        }
        let whole = when.floor();
        DateTime::there(whole as i128 * 1_000_000 + nearest((when - whole) * 1e6), zone)
    }
    pub fn fromordinal(n: i64) -> Res<DateTime> {
        if n < 1 {
            return bad("ordinal must be >= 1");
        }
        Ok(DateTime::at(i128::from(n - EPOCH) * DAY, None)?.date())
    }
    /// Seconds since 1970 of a time by the system's clock, as CPython finds it
    fn local_to_utc(&self) -> Res<i128> {
        let t = self.reading().div_euclid(1_000_000);
        let local = |u: i128| DateTime::local(u * 1_000_000).map(|d| d.reading().div_euclid(1_000_000));
        let a = local(t)? - t;
        let u1 = t - a;
        let t1 = local(u1)?;
        let b = if t1 == t {
            let u2 = u1 - 86_400;
            let b = local(u2)? - u2;
            if a == b {
                return Ok(u1);
            }
            b
        } else {
            t1 - u1
        };
        let u2 = t - b;
        if local(u2)? == t {
            return Ok(u2);
        }
        Ok(if t1 == t { u1 } else { u1.max(u2) })
    }
    pub fn timestamp(&self) -> Res<f64> {
        if self.zone.is_some() {
            return Ok(self.moment() as f64 / 1e6);
        }
        Ok(self.local_to_utc()? as f64 + self.microsecond as f64 / 1e6)
    }
    pub fn astimezone(&self, zone: Option<Zone>) -> Res<DateTime> {
        let moment = match &self.zone {
            Some(_) => self.moment(),
            None => self.local_to_utc()? * 1_000_000 + i128::from(self.microsecond),
        };
        let zone = match zone {
            Some(zone) => zone,
            None => {
                let seconds = (DateTime::local(moment)?.reading() - moment) / 1_000_000;
                Zone { seconds: seconds as i64, name: None, system: true }
            }
        };
        DateTime::there(moment, Some(zone))
    }
    pub fn zone(&self) -> Option<Zone> {
        self.zone.clone()
    }
    pub fn utcoffset(&self) -> Option<Delta> {
        self.zone.as_ref().map(|z| Delta(i128::from(z.seconds) * 1_000_000))
    }
    pub fn tzname(&self) -> Option<Str> {
        self.zone.as_ref().map(|z| Str::from(z.label()))
    }
    /// A copy with some parts changed; `zone` is there if that is one of them
    pub fn replace(&self, parts: [Option<i64>; 7], zone: Option<Option<Zone>>) -> Res<DateTime> {
        let old = [self.year, self.month, self.day, self.hour, self.minute, self.second, self.microsecond];
        let [year, month, day, h, m, s, us]: [i64; 7] = std::array::from_fn(|i| parts[i].unwrap_or(old[i]));
        let made = DateTime::new(year, month, day, [h, m, s, us], zone.unwrap_or_else(|| self.zone.clone()))?;
        Ok(if self.date_only { made.date() } else { made })
    }
    pub fn plus(&self, by: &Delta) -> Res<DateTime> {
        if self.date_only {
            return Ok(DateTime::at(self.reading() + i128::from(by.days()) * DAY, None)?.date());
        }
        DateTime::at(self.reading() + by.0, self.zone.clone())
    }
    pub fn minus(&self, by: &Delta) -> Res<DateTime> {
        if self.date_only {
            return Ok(DateTime::at(self.reading() - i128::from(by.days()) * DAY, None)?.date());
        }
        DateTime::at(self.reading() - by.0, self.zone.clone())
    }
    pub fn since(&self, other: &DateTime) -> Res<Delta> {
        if self.date_only != other.date_only {
            return wrong(&format!("unsupported operand type(s) for -: '{}' and '{}'", self.qualified_name(), other.qualified_name()));
        }
        if self.zone.is_some() != other.zone.is_some() {
            return wrong("can't subtract offset-naive and offset-aware datetimes");
        }
        Delta::checked(self.moment() - other.moment())
    }
    pub fn date(&self) -> DateTime {
        DateTime { hour: 0, minute: 0, second: 0, microsecond: 0, zone: None, date_only: true, ..self.clone() }
    }
    pub fn toordinal(&self) -> i64 {
        let y = self.year - 1;
        y * 365 + y / 4 - y / 100 + y / 400 + self.yday()
    }
    fn yday(&self) -> i64 {
        (1..self.month).map(|m| month_days(self.year, m)).sum::<i64>() + self.day
    }
    pub fn weekday(&self) -> i64 {
        (self.toordinal() + 6) % 7
    }
    pub fn isoweekday(&self) -> i64 {
        self.weekday() + 1
    }
    pub fn isoformat(&self) -> Str {
        self.iso('T', "auto").unwrap_or_else(|_| s(""))
    }
    pub fn iso(&self, between: char, spec: &str) -> Res<Str> {
        let mut text = format!("{:04}-{:02}-{:02}", self.year, self.month, self.day);
        if self.date_only {
            return Ok(Str::from(text));
        }
        text.push(between);
        let spec = if spec != "auto" { spec } else if self.microsecond != 0 { "microseconds" } else { "seconds" };
        let (h, m, sec, us) = (self.hour, self.minute, self.second, self.microsecond);
        text.push_str(&match spec {
            "hours" => format!("{h:02}"),
            "minutes" => format!("{h:02}:{m:02}"),
            "seconds" => format!("{h:02}:{m:02}:{sec:02}"),
            "milliseconds" => format!("{h:02}:{m:02}:{sec:02}.{:03}", us / 1000),
            "microseconds" => format!("{h:02}:{m:02}:{sec:02}.{us:06}"),
            _ => return bad("Unknown timespec value"),
        });
        if let Some(zone) = &self.zone {
            text.push_str(&distance(zone.seconds, ":"));
        }
        Ok(Str::from(text))
    }
    pub fn strftime(&self, format: &str) -> Res<Str> {
        // what `time.strftime` does not know is put in first
        let mut ready = String::new();
        let mut chars = format.chars();
        while let Some(c) = chars.next() {
            ready.push(c);
            if c != '%' {
                continue;
            }
            let code = chars.next();
            let text = match code {
                Some('f') => format!("{:06}", self.microsecond),
                Some('z') => self.zone.as_ref().map_or(String::new(), |z| distance(z.seconds, "")),
                Some('Z') => self.zone.as_ref().map_or(String::new(), |z| z.label().replace('%', "%%")),
                other => {
                    ready.extend(other);
                    continue;
                }
            };
            ready.pop();
            ready.push_str(&text);
        }
        let t = self;
        TimeTuple { year: t.year, mon: t.month, mday: t.day, hour: t.hour, min: t.minute, sec: t.second, wday: t.weekday(), yday: t.yday(), isdst: -1 }.strftime(&ready)
    }
    /// What `isoformat` writes, and the other forms Python 3.12 reads
    pub fn fromisoformat(text: &str, date_only: bool) -> Res<DateTime> {
        let wrong = || Exc::new("ValueError", &format!("Invalid isoformat string: {}", str_repr(text)));
        let number = |t: &str| t.bytes().all(|c| c.is_ascii_digit()).then(|| t.parse::<i64>().ok()).flatten().ok_or_else(wrong);
        if !text.is_ascii() {
            // only the character between date and time may be any
            if date_only || text.chars().nth(10).is_none_or(|c| c.is_ascii()) {
                return Err(wrong());
            }
            let plain: String = text.chars().enumerate().map(|(i, c)| if i == 10 { 'T' } else { c }).collect();
            return if plain.is_ascii() { DateTime::fromisoformat(&plain, false).map_err(|_| wrong()) } else { Err(wrong()) };
        }
        if text.contains('W') {
            cannot("fromisoformat() of a date by its week");
        }
        let dashed = text.as_bytes().get(4) == Some(&b'-');
        let size = if dashed { 10 } else { 8 };
        if text.len() < size || dashed && text.as_bytes()[7] != b'-' {
            return Err(wrong());
        }
        let (day, rest) = text.split_at(size);
        let parts = if dashed { [&day[..4], &day[5..7], &day[8..]] } else { [&day[..4], &day[4..6], &day[6..]] };
        let [year, month, day] = [number(parts[0])?, number(parts[1])?, number(parts[2])?];
        if date_only {
            return if rest.is_empty() { DateTime::new_date(year, month, day) } else { Err(wrong()) };
        }
        if rest.is_empty() {
            return DateTime::new(year, month, day, [0; 4], None);
        }
        let rest = &rest[1..];
        // hours, minutes, seconds and parts of one
        let clock = |text: &str| -> Res<[i64; 4]> {
            let (whole, part) = text.split_once(['.', ',']).map_or((text, None), |(a, b)| (a, Some(b)));
            let pieces: Vec<&str> = if whole.contains(':') {
                whole.split(':').collect()
            } else {
                (0..whole.len()).step_by(2).map(|i| &whole[i..(i + 2).min(whole.len())]).collect()
            };
            if pieces.is_empty() || pieces.len() > 3 || pieces.iter().any(|p| p.len() != 2) || part.is_some() && pieces.len() != 3 {
                return Err(wrong());
            }
            let mut out = [0; 4];
            for (to, piece) in out.iter_mut().zip(pieces) {
                *to = number(piece)?;
            }
            if let Some(part) = part {
                number(part)?;
                if part.is_empty() {
                    return Err(wrong());
                }
                out[3] = number(&format!("{part:0<6}")[..6])?;
            }
            Ok(out)
        };
        let (time, zone) = match rest.find(['+', '-', 'Z']) {
            None => (rest, None),
            Some(at) if &rest[at..] == "Z" => (&rest[..at], Some(Zone::utc())),
            Some(at) => {
                let [h, m, sec, us] = clock(&rest[at + 1..])?;
                let size = i128::from(h * 3600 + m * 60 + sec) * 1_000_000 + i128::from(us);
                let offset = Delta(if rest.as_bytes()[at] == b'-' { -size } else { size });
                (&rest[..at], Some(Zone::new(&offset, None)?))
            }
        };
        DateTime::new(year, month, day, clock(time)?, zone)
    }
    pub fn strptime(text: &str, format: &str) -> Res<DateTime> {
        let mismatch =
            || Exc::new("ValueError", &format!("time data {} does not match format {}", str_repr(text), str_repr(format)));
        let mut out = DateTime { year: 1900, ..DateTime::lowest() };
        let (mut half, mut hour12) = (None, None);
        let mut rest = text;
        let mut chars = format.chars();
        while let Some(c) = chars.next() {
            if c.is_whitespace() {
                rest = rest.trim_start();
                continue;
            }
            if c != '%' {
                rest = rest.strip_prefix(c).ok_or_else(mismatch)?;
                continue;
            }
            let code = chars.next().unwrap_or('%');
            let named = |names: &[&'static str], whole: bool| {
                let size = |m: &str| if whole { m.len() } else { 3.min(m.len()) };
                let hit = names.iter().position(|m| rest.get(..size(m)).is_some_and(|r| r.eq_ignore_ascii_case(&m[..size(m)])));
                hit.map(|i| (i as i64, size(names[i])))
            };
            let hit = match code {
                'b' | 'B' => Some(named(&MONTHS, code == 'B')),
                'a' | 'A' => Some(named(&DAYS, code == 'A')),
                'p' => Some(named(&["AM", "PM"], true)),
                _ => None,
            };
            if let Some(hit) = hit {
                let (i, used) = hit.ok_or_else(mismatch)?;
                rest = &rest[used..];
                match code {
                    'b' | 'B' => out.month = i + 1,
                    'p' => half = Some(i),
                    _ => {}
                }
                continue;
            }
            if code == '%' {
                rest = rest.strip_prefix('%').ok_or_else(mismatch)?;
                continue;
            }
            if code == 'f' {
                let digits = rest.bytes().take(6).take_while(u8::is_ascii_digit).count();
                if digits == 0 {
                    return Err(mismatch());
                }
                out.microsecond = format!("{:0<6}", &rest[..digits]).parse().unwrap_or(0);
                rest = &rest[digits..];
                continue;
            }
            if code == 'z' {
                if let Some(left) = rest.strip_prefix('Z') {
                    (out.zone, rest) = (Some(Zone::utc()), left);
                    continue;
                }
                let sign = if rest.starts_with('-') { -1 } else if rest.starts_with('+') { 1 } else { return Err(mismatch()) };
                let two = |t: &str| t.get(..2).filter(|d| d.bytes().all(|c| c.is_ascii_digit())).and_then(|d| d.parse::<i64>().ok());
                let hours = two(&rest[1..]).ok_or_else(mismatch)?;
                let after = &rest[3..];
                let after = after.strip_prefix(':').unwrap_or(after);
                let minutes = two(after).filter(|m| *m < 60).ok_or_else(mismatch)?;
                rest = &after[2..];
                if rest.starts_with(|c: char| c == ':' || c.is_ascii_digit()) {
                    cannot("strptime() of a time zone with seconds");
                }
                out.zone = Some(Zone::new(&Delta(i128::from(sign * (hours * 3600 + minutes * 60)) * 1_000_000), None)?);
                continue;
            }
            // Take as many digits as are allowed and still in range, as Python's pattern does
            let (least, most, low, high) = match code {
                'Y' => (4, 4, 0, 9999),
                'y' => (2, 2, 0, 99),
                'm' => (1, 2, 1, 12),
                'd' => (1, 2, 1, 31),
                'H' => (1, 2, 0, 23),
                'I' => (1, 2, 1, 12),
                'M' | 'S' => (1, 2, 0, 59),
                _ => return bad(&format!("'%{code}' is not supported by the converted program")),
            };
            let digits = rest.bytes().take(most).take_while(u8::is_ascii_digit).count();
            let fits = (least..=digits).rev().find_map(|n| {
                let value: i64 = rest[..n].parse().ok()?;
                (low..=high).contains(&value).then_some((n, value))
            });
            let (used, value) = fits.ok_or_else(mismatch)?;
            rest = &rest[used..];
            match code {
                'Y' => out.year = value,
                'y' => out.year = value + if value < 69 { 2000 } else { 1900 },
                'm' => out.month = value,
                'd' => out.day = value,
                'H' => out.hour = value,
                'I' => hour12 = Some(value),
                'M' => out.minute = value,
                _ => out.second = value,
            }
        }
        if !rest.is_empty() {
            return bad(&format!("unconverted data remains: {rest}"));
        }
        if let Some(hour) = hour12 {
            out.hour = hour % 12 + if half == Some(1) { 12 } else { 0 };
        }
        DateTime::new(out.year, out.month, out.day, [out.hour, out.minute, out.second, out.microsecond], out.zone)
    }
}

impl Object for DateTime {
    fn class_name(&self) -> &'static str {
        if self.date_only { "date" } else { "datetime" }
    }
    fn qualified_name(&self) -> &'static str {
        if self.date_only { "datetime.date" } else { "datetime.datetime" }
    }
    fn classes(&self) -> &'static [&'static str] {
        if self.date_only { &["date"] } else { &["datetime", "date"] }
    }
    fn address(&self) -> usize {
        self as *const DateTime as usize
    }
    fn obj_repr(&self) -> String {
        if self.date_only {
            return format!("datetime.date({}, {}, {})", self.year, self.month, self.day);
        }
        let mut text = format!("datetime.datetime({}, {}, {}, {}, {}", self.year, self.month, self.day, self.hour, self.minute);
        if self.second != 0 || self.microsecond != 0 {
            text.push_str(&format!(", {}", self.second));
        }
        if self.microsecond != 0 {
            text.push_str(&format!(", {}", self.microsecond));
        }
        if let Some(zone) = &self.zone {
            text.push_str(&format!(", tzinfo={}", zone.obj_repr()));
        }
        text + ")"
    }
    fn obj_str(&self) -> String {
        self.iso(' ', "auto").map_or(String::new(), |t| t.to_string())
    }
    fn obj_format(&self, spec: &str) -> Res<String> {
        if spec.is_empty() {
            return Ok(self.obj_str());
        }
        self.strftime(spec).map(|t| t.to_string())
    }
    fn obj_eq(&self, other: &DateTime) -> bool {
        self.date_only == other.date_only && self.zone.is_some() == other.zone.is_some() && self.moment() == other.moment()
    }
    fn obj_hash(&self) -> u64 {
        Str::from(self.moment().to_string()).py_hash()
    }
    fn obj_cmp(&self, other: &DateTime) -> Res<std::cmp::Ordering> {
        if self.date_only != other.date_only {
            return wrong(&format!("can't compare {} to {}", self.qualified_name(), other.qualified_name()));
        }
        if self.zone.is_some() != other.zone.is_some() {
            return wrong("can't compare offset-naive and offset-aware datetimes");
        }
        Ok(self.moment().cmp(&other.moment()))
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(Value::Int(match name {
            "year" => self.year,
            "month" => self.month,
            "day" => self.day,
            "hour" if !self.date_only => self.hour,
            "minute" if !self.date_only => self.minute,
            "second" if !self.date_only => self.second,
            "microsecond" if !self.date_only => self.microsecond,
            _ => cannot("this attribute of a date of unknown type"),
        }))
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        match (name, args.as_slice()) {
            ("isoformat", []) => Ok(Value::Str(self.isoformat())),
            ("isoformat", [Value::Str(between)]) if between.chars().count() == 1 => {
                self.iso(between.chars().next().unwrap_or('T'), "auto").map(Value::Str)
            }
            ("strftime", [Value::Str(format)]) => self.strftime(format).map(Value::Str),
            ("weekday", []) => Ok(Value::Int(self.weekday())),
            ("timestamp", []) if !self.date_only => self.timestamp().map(Value::Float),
            _ => cannot("this on a date of unknown type"),
        }
    }
}

/// `time.struct_time`
#[derive(Clone, PartialEq, PartialOrd)]
pub struct TimeTuple {
    pub year: i64,
    pub mon: i64,
    pub mday: i64,
    pub hour: i64,
    pub min: i64,
    pub sec: i64,
    /// Monday is 0
    pub wday: i64,
    pub yday: i64,
    pub isdst: i64,
}

/// What the C library fills in for a moment in local time
#[repr(C)]
struct Broken {
    sec: i32,
    min: i32,
    hour: i32,
    mday: i32,
    mon: i32,
    year: i32,
    wday: i32,
    yday: i32,
    isdst: i32,
    /// Some systems keep more here
    more: [u64; 4],
}
#[cfg(windows)]
extern "C" {
    fn _localtime64_s(out: *mut Broken, when: *const i64) -> i32;
}
#[cfg(not(windows))]
extern "C" {
    fn localtime_r(when: *const i64, out: *mut Broken) -> *mut Broken;
}

impl TimeTuple {
    fn seconds(when: f64) -> Res<i64> {
        if when.is_nan() {
            return Err(Exc::new("ValueError", "Invalid value NaN (not a number)"));
        }
        if when.abs() >= 9.3e18 {
            return Err(Exc::new("OverflowError", "timestamp out of range for platform time_t"));
        }
        Ok(when.floor() as i64)
    }
    pub fn gmtime(when: f64) -> Res<TimeTuple> {
        let whole = TimeTuple::seconds(when)?;
        let (days, rest) = (whole.div_euclid(86400), whole.rem_euclid(86400));
        // the calendar repeats every 400 years of 146097 days; they start in March
        let z = days + 719468;
        let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let m = (5 * doy + 2) / 153;
        let (mday, mon) = (doy - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
        let year = yoe + era * 400 + i64::from(mon <= 2);
        if !(0..=9999).contains(&year) || cfg!(windows) && whole < -43200 {
            return Err(Exc::new("OSError", "[Errno 22] Invalid argument"));
        }
        let yday = (1..mon).map(|m| month_days(year, m)).sum::<i64>() + mday;
        Ok(TimeTuple { year, mon, mday, hour: rest / 3600, min: rest / 60 % 60, sec: rest % 60, wday: (days + 3).rem_euclid(7), yday, isdst: 0 })
    }
    pub fn localtime(when: f64) -> Res<TimeTuple> {
        let whole = TimeTuple::seconds(when)?;
        let mut b = Broken { sec: 0, min: 0, hour: 0, mday: 0, mon: 0, year: 0, wday: 0, yday: 0, isdst: 0, more: [0; 4] };
        #[cfg(windows)]
        let worked = unsafe { _localtime64_s(&mut b, &whole) } == 0;
        #[cfg(not(windows))]
        let worked = !unsafe { localtime_r(&whole, &mut b) }.is_null();
        if !worked {
            return Err(Exc::new("OSError", "[Errno 22] Invalid argument"));
        }
        let n = i64::from;
        Ok(TimeTuple {
            year: n(b.year) + 1900,
            mon: n(b.mon) + 1,
            mday: n(b.mday),
            hour: n(b.hour),
            min: n(b.min),
            sec: n(b.sec),
            wday: (n(b.wday) + 6) % 7,
            yday: n(b.yday) + 1,
            isdst: n(b.isdst),
        })
    }
    pub fn strftime(&self, format: &str) -> Res<Str> {
        let mut out = String::new();
        let mut chars = format.chars();
        let (day, month) = (DAYS[self.wday as usize], MONTHS[self.mon as usize - 1]);
        let hour12 = (self.hour + 11) % 12 + 1;
        while let Some(c) = chars.next() {
            if c != '%' {
                out.push(c);
                continue;
            }
            match chars.next() {
                Some('Y') => out.push_str(&self.year.to_string()),
                Some('y') if cfg!(windows) && self.year < 1900 => {
                    return Err(Exc::new("ValueError", "format %y requires year >= 1900 on Windows"));
                }
                Some('y') => out.push_str(&format!("{:02}", self.year % 100)),
                Some('m') => out.push_str(&format!("{:02}", self.mon)),
                Some('d') => out.push_str(&format!("{:02}", self.mday)),
                Some('e') => out.push_str(&format!("{:2}", self.mday)),
                Some('H') => out.push_str(&format!("{:02}", self.hour)),
                Some('I') => out.push_str(&format!("{hour12:02}")),
                Some('M') => out.push_str(&format!("{:02}", self.min)),
                Some('S') => out.push_str(&format!("{:02}", self.sec)),
                Some('p') => out.push_str(if self.hour < 12 { "AM" } else { "PM" }),
                Some('j') => out.push_str(&format!("{:03}", self.yday)),
                Some('B') => out.push_str(month),
                Some('b') => out.push_str(&month[..3]),
                Some('A') => out.push_str(day),
                Some('a') => out.push_str(&day[..3]),
                Some('w') => out.push_str(&((self.wday + 1) % 7).to_string()),
                Some('U') => out.push_str(&format!("{:02}", (self.yday + 6 - (self.wday + 1) % 7) / 7)),
                Some('W') => out.push_str(&format!("{:02}", (self.yday + 6 - self.wday) / 7)),
                Some('F') => out.push_str(&format!("{}-{:02}-{:02}", self.year, self.mon, self.mday)),
                Some('T') => out.push_str(&format!("{:02}:{:02}:{:02}", self.hour, self.min, self.sec)),
                Some('%') => out.push('%'),
                other => {
                    let text = format!("the converted program does not know %{} in strftime", other.map_or(String::new(), String::from));
                    return Err(Exc::new("NotImplementedError", &text));
                }
            }
        }
        Ok(Str::from(out))
    }
}

impl Object for TimeTuple {
    fn class_name(&self) -> &'static str {
        "struct_time"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["struct_time"]
    }
    fn address(&self) -> usize {
        self as *const TimeTuple as usize
    }
    fn obj_repr(&self) -> String {
        let t = self;
        format!(
            "time.struct_time(tm_year={}, tm_mon={}, tm_mday={}, tm_hour={}, tm_min={}, tm_sec={}, tm_wday={}, tm_yday={}, tm_isdst={})",
            t.year, t.mon, t.mday, t.hour, t.min, t.sec, t.wday, t.yday, t.isdst
        )
    }
    fn obj_str(&self) -> String {
        self.obj_repr()
    }
    fn obj_eq(&self, other: &TimeTuple) -> bool {
        self == other
    }
    fn obj_hash(&self) -> u64 {
        Str::from(self.obj_repr()).py_hash()
    }
    fn obj_cmp(&self, other: &TimeTuple) -> Res<std::cmp::Ordering> {
        Ok(self.partial_cmp(other).unwrap_or(std::cmp::Ordering::Equal))
    }
}
