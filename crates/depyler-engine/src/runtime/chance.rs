// `random`: the same numbers as CPython for the same seed (the Mersenne
// Twister, and the way CPython draws from it)
use super::*;

const SIZE: usize = 624;

struct State {
    words: [u32; SIZE],
    at: usize,
    /// The second of the two numbers `gauss` makes at a time
    spare: Option<f64>,
}

#[derive(Clone)]
pub struct Random(Rc<RefCell<State>>);

static SHARED: thread::Program<Random> = thread::Program::new(|| thread::ProgramCell::new(Random::unseeded()));

/// What `random.random()` and the other functions of the module draw from
pub fn shared() -> Random {
    SHARED.with(Random::clone)
}

impl State {
    fn from_word(seed: u32) -> State {
        let mut words = [seed; SIZE];
        for i in 1..SIZE {
            let last = words[i - 1];
            words[i] = (last ^ last >> 30).wrapping_mul(1_812_433_253).wrapping_add(i as u32);
        }
        State { words, at: SIZE, spare: None }
    }
    fn from_key(key: &[u32]) -> State {
        let mut state = State::from_word(19_650_218);
        let words = &mut state.words;
        let (mut i, mut j) = (1, 0);
        for _ in 0..SIZE.max(key.len()) {
            let last = words[i - 1];
            words[i] = (words[i] ^ (last ^ last >> 30).wrapping_mul(1_664_525)).wrapping_add(key[j]).wrapping_add(j as u32);
            i += 1;
            if i >= SIZE {
                words[0] = words[SIZE - 1];
                i = 1;
            }
            j = (j + 1) % key.len();
        }
        for _ in 1..SIZE {
            let last = words[i - 1];
            words[i] = (words[i] ^ (last ^ last >> 30).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
            i += 1;
            if i >= SIZE {
                words[0] = words[SIZE - 1];
                i = 1;
            }
        }
        words[0] = 0x8000_0000;
        state
    }
    fn word(&mut self) -> u32 {
        if self.at >= SIZE {
            let words = &mut self.words;
            for i in 0..SIZE {
                let y = words[i] & 0x8000_0000 | words[(i + 1) % SIZE] & 0x7fff_ffff;
                words[i] = words[(i + 397) % SIZE] ^ y >> 1 ^ if y & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.at = 0;
        }
        let mut y = self.words[self.at];
        self.at += 1;
        y ^= y >> 11;
        y ^= y << 7 & 0x9d2c_5680;
        y ^= y << 15 & 0xefc6_0000;
        y ^ y >> 18
    }
}

impl Random {
    fn of(state: State) -> Random {
        Random(Rc::new(RefCell::new(state)))
    }
    pub fn unseeded() -> Random {
        use std::hash::{BuildHasher, Hasher};
        let any = || std::collections::hash_map::RandomState::new().build_hasher().finish() as u32;
        Random::of(State::from_key(&std::array::from_fn::<u32, 8, _>(|_| any())))
    }
    pub fn seeded(seed: i64) -> Random {
        let n = seed.unsigned_abs();
        let key = [n as u32, (n >> 32) as u32];
        Random::of(State::from_key(if key[1] == 0 { &key[..1] } else { &key }))
    }
    /// From a seed whose type is only known at run time
    pub fn from_value(seed: &Value) -> Res<Random> {
        match seed {
            Value::None => Ok(Random::unseeded()),
            Value::Int(n) => Ok(Random::seeded(*n)),
            Value::Bool(b) => Ok(Random::seeded(i64::from(*b))),
            Value::Str(_) | Value::Bytes(_) | Value::Float(_) => cannot("a seed of a type only known at run time that is no whole number"),
            _ => Err(Exc::new("TypeError", "The only supported seed types are: None,\nint, float, str, bytes, and bytearray.")),
        }
    }
    /// From a text or bytes, and their SHA-512
    pub fn from_data(data: &[u8], digest: &Bytes) -> Random {
        let all: Vec<u8> = [data, &digest[..]].concat();
        let mut key: Vec<u32> = all.rchunks(4).map(|part| part.iter().fold(0, |n, b| n << 8 | u32::from(*b))).collect();
        while key.len() > 1 && key.last() == Some(&0) {
            key.pop();
        }
        Random::of(State::from_key(&key))
    }
    /// `seed()`: start again as `other` does
    pub fn restart(&self, other: Random) {
        self.0.swap(&other.0);
    }
    pub fn random(&self) -> f64 {
        let mut state = self.0.borrow_mut();
        let (a, b) = (state.word() >> 5, state.word() >> 6);
        (f64::from(a) * 67_108_864.0 + f64::from(b)) / 9_007_199_254_740_992.0
    }
    fn bits(&self, count: u32) -> u64 {
        let mut state = self.0.borrow_mut();
        if count <= 32 {
            return u64::from(state.word() >> (32 - count));
        }
        let low = u64::from(state.word());
        low | u64::from(state.word() >> (64 - count)) << 32
    }
    pub fn getrandbits(&self, count: i64) -> Res<i64> {
        match count {
            0 => Ok(0),
            1..=63 => Ok(self.bits(count as u32) as i64),
            ..=-1 => Err(Exc::new("ValueError", "number of bits must be non-negative")),
            _ => cannot("getrandbits() of more than 63 bits"),
        }
    }
    /// A whole number from 0 up to but not including `n`
    fn below(&self, n: u64) -> u64 {
        let count = 64 - n.leading_zeros();
        loop {
            let made = self.bits(count);
            if made < n {
                return made;
            }
        }
    }
    pub fn upto(&self, n: i64) -> Res<i64> {
        if n <= 0 {
            return Err(Exc::new("ValueError", "empty range for randrange()"));
        }
        Ok(self.below(n as u64) as i64)
    }
    pub fn randrange(&self, low: i64, high: i64) -> Res<i64> {
        if low >= high {
            return Err(Exc::new("ValueError", &format!("empty range in randrange({low}, {high})")));
        }
        Ok(low.wrapping_add(self.below(high.wrapping_sub(low) as u64) as i64))
    }
    pub fn stepped(&self, low: i64, high: i64, step: i64) -> Res<i64> {
        if step == 1 {
            return self.randrange(low, high);
        }
        if step == 0 {
            return Err(Exc::new("ValueError", "zero step for randrange()"));
        }
        let (width, step) = (i128::from(high) - i128::from(low), i128::from(step));
        let n = (width + step - step.signum()) / step;
        if n <= 0 || (width > 0) != (step > 0) {
            return Err(Exc::new("ValueError", &format!("empty range in randrange({low}, {high}, {step})")));
        }
        Ok((i128::from(low) + step * i128::from(self.below(n as u64))) as i64)
    }
    pub fn uniform(&self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }
    pub fn gauss(&self, mu: f64, sigma: f64) -> f64 {
        let spare = self.0.borrow_mut().spare.take();
        let z = spare.unwrap_or_else(|| {
            let turn = self.random() * std::f64::consts::TAU;
            let far = (-2.0 * (1.0 - self.random()).ln()).sqrt();
            self.0.borrow_mut().spare = Some(turn.sin() * far);
            turn.cos() * far
        });
        mu + z * sigma
    }
    pub fn choice<T: Py>(&self, items: impl Iterator<Item = T>) -> Res<T> {
        let items: Vec<T> = items.collect();
        if items.is_empty() {
            return Err(Exc::new("IndexError", "Cannot choose from an empty sequence"));
        }
        Ok(items[self.below(items.len() as u64) as usize].clone())
    }
    pub fn choices<T: Py>(&self, items: impl Iterator<Item = T>, weights: Option<Vec<f64>>, count: i64) -> Res<List<T>> {
        let items: Vec<T> = items.collect();
        let count = count.max(0);
        let Some(weights) = weights else {
            if items.is_empty() && count > 0 {
                return Err(Exc::new("IndexError", "list index out of range"));
            }
            return Ok(List::collect((0..count).map(|_| items[(self.random() * items.len() as f64).floor() as usize].clone())));
        };
        if weights.len() != items.len() {
            return Err(Exc::new("ValueError", "The number of weights does not match the population"));
        }
        let sums: Vec<f64> = weights.iter().scan(0.0, |sum, w| { *sum += w; Some(*sum) }).collect();
        let total = sums.last().copied().unwrap_or(0.0);
        if total <= 0.0 {
            return Err(Exc::new("ValueError", "Total of weights must be greater than zero"));
        }
        if !total.is_finite() {
            return Err(Exc::new("ValueError", "Total of weights must be finite"));
        }
        let last = items.len() - 1;
        Ok(List::collect((0..count).map(|_| {
            let x = self.random() * total;
            items[sums[..last].partition_point(|s| *s <= x)].clone()
        })))
    }
    pub fn shuffle<T: Py>(&self, list: &List<T>) {
        let mut items = list.0.borrow_mut();
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i as u64 + 1) as usize);
        }
    }
    pub fn sample<T: Py>(&self, items: impl Iterator<Item = T>, count: i64) -> Res<List<T>> {
        let mut pool: Vec<T> = items.collect();
        let n = pool.len();
        let Some(count) = usize::try_from(count).ok().filter(|k| *k <= n) else {
            return Err(Exc::new("ValueError", "Sample larger than population or is negative"));
        };
        // whichever takes less room: a list of what is left or a set of what is gone
        let mut room = 21usize;
        if count > 5 {
            room += 4usize.pow(((count as f64 * 3.0).ln() / 4f64.ln()).ceil() as u32);
        }
        if n <= room {
            return Ok(List::collect((0..count).map(|i| {
                let j = self.below((n - i) as u64) as usize;
                let made = pool[j].clone();
                pool[j] = pool[n - i - 1].clone();
                made
            })));
        }
        let mut gone = std::collections::HashSet::new();
        Ok(List::collect((0..count).map(|_| loop {
            let j = self.below(n as u64) as usize;
            if gone.insert(j) {
                break pool[j].clone();
            }
        })))
    }
}

impl Object for Random {
    fn class_name(&self) -> &'static str {
        "Random"
    }
    fn qualified_name(&self) -> &'static str {
        "random.Random"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["Random"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<random.Random object at 0x{:016X}>", self.address())
    }
}
