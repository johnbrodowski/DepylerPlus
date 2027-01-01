// `hashlib`
use super::*;

/// From the cube roots of the first 80 primes. SHA-224 and SHA-256 use the
/// upper half of the first 64
const CUBES: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
    0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
    0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
    0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
    0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
    0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
    0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
    0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
    0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
    0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
    0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
    0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
    0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
    0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
    0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
    0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
    0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
    0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
];
/// From the square roots of the first 16 primes: where the SHA-2 family starts
const SQUARES: [u64; 16] = [
    0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
    0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    0xcbbb9d5dc1059ed8, 0x629a292a367cd507, 0x9159015a3070dd17, 0x152fecd8f70e5939,
    0x67332667ffc00b31, 0x8eb44a8768581511, 0xdb0c2e0d64f98fa7, 0x47b5481dbefa4fa4,
];
/// From the sine of 1 to 64, for MD5
const SINES: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
    0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
    0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
    0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
    0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
    0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
    0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
    0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
];
const TURNS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
/// Where MD5 and SHA-1 start
const COUNTING: [u64; 8] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0, 0, 0, 0];

#[derive(Clone, Copy)]
enum Kind {
    Md5,
    Sha1,
    /// SHA-224 and SHA-256
    Short,
    /// SHA-384 and SHA-512
    Long,
}

/// Python's name, how it works, the bytes in a digest, and where it starts
struct Way {
    name: &'static str,
    kind: Kind,
    digest: usize,
    start: fn(usize) -> u64,
}

const WAYS: [Way; 6] = [
    Way { name: "md5", kind: Kind::Md5, digest: 16, start: |i| COUNTING[i] },
    Way { name: "sha1", kind: Kind::Sha1, digest: 20, start: |i| COUNTING[i] },
    Way { name: "sha224", kind: Kind::Short, digest: 28, start: |i| SQUARES[i + 8] & 0xffff_ffff },
    Way { name: "sha256", kind: Kind::Short, digest: 32, start: |i| SQUARES[i] >> 32 },
    Way { name: "sha384", kind: Kind::Long, digest: 48, start: |i| SQUARES[i + 8] },
    Way { name: "sha512", kind: Kind::Long, digest: 64, start: |i| SQUARES[i] },
];
/// Other names Python knows a hash by
const ALIASES: [(&str, &str); 9] = [
    ("ssl3-md5", "md5"),
    ("sha-1", "sha1"),
    ("ssl3-sha1", "sha1"),
    ("sha-224", "sha224"),
    ("sha-256", "sha256"),
    ("sha-384", "sha384"),
    ("sha-512", "sha512"),
    ("md5-sha1", ""),
    ("sm3", ""),
];

#[derive(Clone)]
struct State {
    way: &'static Way,
    words: [u64; 8],
    /// What does not fill a block yet
    rest: Vec<u8>,
    length: u128,
}

fn words32(block: &[u8], read: fn([u8; 4]) -> u32) -> Vec<u32> {
    block.chunks_exact(4).map(|c| read([c[0], c[1], c[2], c[3]])).collect()
}

fn md5(state: &mut [u32; 4], block: &[u8]) {
    let w = words32(block, u32::from_le_bytes);
    let [mut a, mut b, mut c, mut d] = *state;
    for i in 0..64 {
        let (f, at) = match i / 16 {
            0 => (b & c | !b & d, i),
            1 => (d & b | !d & c, (5 * i + 1) % 16),
            2 => (b ^ c ^ d, (3 * i + 5) % 16),
            _ => (c ^ (b | !d), 7 * i % 16),
        };
        let sum = a.wrapping_add(f).wrapping_add(SINES[i]).wrapping_add(w[at]);
        (a, d, c) = (d, c, b);
        b = b.wrapping_add(sum.rotate_left(TURNS[i / 16][i % 4]));
    }
    for (kept, x) in state.iter_mut().zip([a, b, c, d]) {
        *kept = kept.wrapping_add(x);
    }
}

fn sha1(state: &mut [u32; 5], block: &[u8]) {
    let mut w = words32(block, u32::from_be_bytes);
    for i in 16..80 {
        w.push((w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1));
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (i, x) in w.iter().enumerate() {
        let (f, k) = match i / 20 {
            0 => (b & c | !b & d, 0x5a827999u32),
            1 => (b ^ c ^ d, 0x6ed9eba1),
            2 => (b & c | b & d | c & d, 0x8f1bbcdc),
            _ => (b ^ c ^ d, 0xca62c1d6),
        };
        let sum = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*x);
        (e, d, c, b, a) = (d, c, b.rotate_left(30), a, sum);
    }
    for (kept, x) in state.iter_mut().zip([a, b, c, d, e]) {
        *kept = kept.wrapping_add(x);
    }
}

/// SHA-2 with words of one size: its rounds, and how far each step turns them
macro_rules! sha2 {
    ($name:ident, $word:ty, $rounds:literal, $cube:expr, $early:expr, $late:expr, $e:expr, $a:expr) => {
        fn $name(state: &mut [$word; 8], block: &[u8]) {
            const SIZE: usize = std::mem::size_of::<$word>();
            let mut w: [$word; $rounds] = [0; $rounds];
            for (x, c) in w.iter_mut().zip(block.chunks_exact(SIZE)) {
                *x = c.iter().fold(0, |n, b| n << 8 | <$word>::from(*b));
            }
            let mix = |x: $word, by: [u32; 3]| x.rotate_right(by[0]) ^ x.rotate_right(by[1]) ^ x >> by[2];
            let turn = |x: $word, by: [u32; 3]| x.rotate_right(by[0]) ^ x.rotate_right(by[1]) ^ x.rotate_right(by[2]);
            for i in 16..$rounds {
                w[i] = w[i - 16].wrapping_add(mix(w[i - 15], $early)).wrapping_add(w[i - 7]).wrapping_add(mix(w[i - 2], $late));
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
            for i in 0..$rounds {
                let cube: $word = $cube(CUBES[i]);
                let one = h.wrapping_add(turn(e, $e)).wrapping_add(e & f ^ !e & g).wrapping_add(cube).wrapping_add(w[i]);
                let two = turn(a, $a).wrapping_add(a & b ^ a & c ^ b & c);
                (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(one), c, b, a, one.wrapping_add(two));
            }
            for (kept, x) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
                *kept = kept.wrapping_add(x);
            }
        }
    };
}
sha2!(short, u32, 64, |k: u64| (k >> 32) as u32, [7, 18, 3], [17, 19, 10], [6, 11, 25], [2, 13, 22]);
sha2!(long, u64, 80, |k: u64| k, [1, 8, 7], [19, 61, 6], [14, 18, 41], [28, 34, 39]);

impl State {
    fn new(way: &'static Way) -> State {
        State { way, words: std::array::from_fn(way.start), rest: Vec::new(), length: 0 }
    }
    fn block(&self) -> usize {
        if matches!(self.way.kind, Kind::Long) { 128 } else { 64 }
    }
    fn compress(&mut self, block: &[u8]) {
        /// The first words, in the size the rounds work in
        fn held<const N: usize>(words: &mut [u64; 8], run: impl Fn(&mut [u32; N], &[u8]), block: &[u8]) {
            let mut state: [u32; N] = std::array::from_fn(|i| words[i] as u32);
            run(&mut state, block);
            for (kept, x) in words.iter_mut().zip(state) {
                *kept = u64::from(x);
            }
        }
        match self.way.kind {
            Kind::Md5 => held(&mut self.words, md5, block),
            Kind::Sha1 => held(&mut self.words, sha1, block),
            Kind::Short => held(&mut self.words, short, block),
            Kind::Long => long(&mut self.words, block),
        }
    }
    fn feed(&mut self, mut data: &[u8]) {
        self.length += data.len() as u128;
        let size = self.block();
        if !self.rest.is_empty() {
            let (now, later) = data.split_at(data.len().min(size - self.rest.len()));
            self.rest.extend_from_slice(now);
            data = later;
            if self.rest.len() < size {
                return;
            }
            let block = std::mem::take(&mut self.rest);
            self.compress(&block);
        }
        let blocks = data.chunks_exact(size);
        self.rest.extend_from_slice(blocks.remainder());
        for block in blocks {
            self.compress(block);
        }
    }
    fn digest(&self) -> Vec<u8> {
        let (mut state, size, bits) = (self.clone(), self.block(), self.length * 8);
        // a 1 bit, zeros, and the length at the very end of a block
        let count = size / 8;
        let zeros = (2 * size - 1 - count - self.rest.len()) % size;
        let mut end = vec![0x80];
        end.resize(1 + zeros, 0);
        match self.way.kind {
            Kind::Md5 => end.extend_from_slice(&bits.to_le_bytes()[..count]),
            _ => end.extend_from_slice(&bits.to_be_bytes()[16 - count..]),
        }
        state.feed(&end);
        let word = |w: &u64| match self.way.kind {
            Kind::Md5 => (*w as u32).to_le_bytes().to_vec(),
            Kind::Long => w.to_be_bytes().to_vec(),
            _ => (*w as u32).to_be_bytes().to_vec(),
        };
        let mut out: Vec<u8> = state.words.iter().flat_map(word).collect();
        out.truncate(self.way.digest);
        out
    }
}

/// What `hashlib.sha256()` and the others give
#[derive(Clone)]
pub struct Hash(Rc<RefCell<State>>);

/// What can be hashed in a value of unknown type
pub fn data(value: &Value) -> Res<Bytes> {
    match value {
        Value::Bytes(data) => Ok(data.clone()),
        Value::Str(_) => Err(Exc::new("TypeError", "Strings must be encoded before hashing")),
        _ => Err(Exc::new("TypeError", "object supporting the buffer API required")),
    }
}

impl Hash {
    /// `hashlib.new(name, data)`
    pub fn new(name: &str, data: &Bytes) -> Res<Hash> {
        let plain = name.to_ascii_lowercase();
        let plain = plain.strip_prefix("sha2-").map_or(plain.clone(), |size| format!("sha-{size}"));
        let known = ALIASES.iter().find(|(alias, _)| *alias == plain).map_or(plain.as_str(), |(_, name)| name);
        let Some(way) = WAYS.iter().find(|way| way.name == known) else {
            // Python may have it, and then this is no error of the program
            let others = ["sha3", "shake", "blake2", "ripemd", "rmd160", "sha512", "sha-512", "keccak", "whirlpool", "md4", "mdc2"];
            if known.is_empty() || others.iter().any(|other| plain.starts_with(other)) {
                unsupported(&format!("the hash {name}"));
            }
            return Err(Exc::new("ValueError", &format!("unsupported hash type {name}")));
        };
        let mut state = State::new(way);
        state.feed(data);
        Ok(Hash(Rc::new(RefCell::new(state))))
    }
    /// `hashlib.file_digest(file, name)`, from where the file is now
    pub fn of_file(file: &files::File, name: &str) -> Res<Hash> {
        let hash = Hash::new(name, &Bytes::from(Vec::new()))?;
        loop {
            let data = file.read_data(Some(1 << 18))?;
            if data.is_empty() {
                return Ok(hash);
            }
            hash.update(&data);
        }
    }
    pub fn update(&self, data: &Bytes) {
        self.0.borrow_mut().feed(data);
    }
    pub fn digest(&self) -> Bytes {
        Bytes::from(self.0.borrow().digest())
    }
    pub fn hexdigest(&self) -> Str {
        Str::from(self.0.borrow().digest().iter().map(|b| format!("{b:02x}")).collect::<String>())
    }
    pub fn copy(&self) -> Hash {
        Hash(Rc::new(RefCell::new(self.0.borrow().clone())))
    }
    pub fn name(&self) -> Str {
        Str::from(self.0.borrow().way.name)
    }
    pub fn digest_size(&self) -> i64 {
        self.0.borrow().way.digest as i64
    }
    pub fn block_size(&self) -> i64 {
        self.0.borrow().block() as i64
    }
}

impl Object for Hash {
    fn class_name(&self) -> &'static str {
        "HASH"
    }
    fn qualified_name(&self) -> &'static str {
        "_hashlib.HASH"
    }
    fn classes(&self) -> &'static [&'static str] {
        &["HASH"]
    }
    fn address(&self) -> usize {
        Rc::as_ptr(&self.0) as *const u8 as usize
    }
    fn obj_repr(&self) -> String {
        format!("<{} _hashlib.HASH object @ 0x{:016X}>", self.name(), self.address())
    }
    fn obj_cmp(&self, _other: &Self) -> Res<Ordering> {
        Err(Exc::new("TypeError", "'<' not supported between instances of '_hashlib.HASH' and '_hashlib.HASH'"))
    }
    fn attr(&self, name: &str) -> Res<Value> {
        Ok(match name {
            "name" => self.name().to_value(),
            "digest_size" => self.digest_size().to_value(),
            "block_size" => self.block_size().to_value(),
            "update" | "digest" | "hexdigest" | "copy" => unsupported("a method of a hash, kept without a call"),
            _ => return Err(no_attribute(self.qualified_name(), name)),
        })
    }
    fn call(&self, name: &str, args: Vec<Value>) -> Res<Value> {
        if name == "update" {
            let [part] = args.as_slice() else {
                return Err(Exc::new("TypeError", &format!("HASH.update() takes exactly one argument ({} given)", args.len())));
            };
            self.update(&data(part)?);
            return Ok(Value::None);
        }
        if matches!(name, "digest" | "hexdigest" | "copy") && !args.is_empty() {
            return Err(Exc::new("TypeError", &format!("HASH.{name}() takes no arguments ({} given)", args.len())));
        }
        Ok(match name {
            "digest" => self.digest().to_value(),
            "hexdigest" => self.hexdigest().to_value(),
            "copy" => self.copy().to_value(),
            _ => return Err(no_attribute(self.qualified_name(), name)),
        })
    }
}
