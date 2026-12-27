// `bisect` and `textwrap.dedent`
use super::*;

/// Where `x` belongs in a sorted sequence. Only `<` is asked, as in Python
pub fn bisect<T: Py, K: Py>(
    length: i64,
    at: impl Fn(i64) -> Res<T>,
    x: &K,
    low: i64,
    high: Option<i64>,
    mut key: impl FnMut(T) -> Res<K>,
    right: bool,
) -> Res<i64> {
    if low < 0 {
        return Err(Exc::new("ValueError", "lo must be non-negative"));
    }
    // Python also reads -1 as "to the end"
    let (mut low, mut high) = (low, high.filter(|h| *h != -1).unwrap_or(length));
    while low < high {
        let middle = low + (high - low) / 2;
        let item = key(at(middle)?)?;
        let before = if right { lt(x, &item)? } else { !lt(&item, x)? };
        if before {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    Ok(low)
}

pub fn insort<T: Py, K: Py>(
    list: &List<T>,
    item: T,
    low: i64,
    high: Option<i64>,
    mut key: impl FnMut(T) -> Res<K>,
    right: bool,
) -> Res<()> {
    let x = key(item.clone())?;
    let at = bisect(list.length(), |i| list.at(i), &x, low, high, key, right)?;
    list.insert(at, item);
    Ok(())
}

/// Remove the indentation every line that has text shares
pub fn dedent(text: &Str) -> Str {
    let text: &str = text;
    let blank = |line: &str| line.bytes().all(|c| c == b' ' || c == b'\t');
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let mut margin: Option<&str> = None;
    for line in text.split('\n').filter(|l| !blank(l)) {
        let mine = &line[..indent(line)];
        margin = Some(match margin {
            None => mine,
            Some(shared) => {
                let same = shared.bytes().zip(mine.bytes()).take_while(|(a, b)| a == b).count();
                &shared[..same]
            }
        });
    }
    let cut = margin.map_or(0, str::len);
    let lines: Vec<&str> = text.split('\n').map(|l| if blank(l) { "" } else { &l[cut..] }).collect();
    Str::from(lines.join("\n"))
}
