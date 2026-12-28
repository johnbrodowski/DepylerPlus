// `base64` and `struct`
use super::*;

// -------------------------------------------------------------- base64 ----

const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64_error(text: &str) -> Exc {
    Exc::new("binascii.Error", text)
}

/// The two characters that stand in for `+` and `/`
fn alternates(altchars: Option<&Bytes>) -> Res<Option<(u8, u8)>> {
    match altchars.map(|a| &a[..]) {
        None => Ok(None),
        Some([plus, slash]) => Ok(Some((*plus, *slash))),
        Some(other) => Err(Exc::new("AssertionError", &Bytes::from(other).repr())),
    }
}

fn swap(data: &mut [u8], from: (u8, u8), to: (u8, u8)) {
    for c in data {
        if *c == from.0 {
            *c = to.0;
        } else if *c == from.1 {
            *c = to.1;
        }
    }
}

pub fn b64encode(data: &Bytes, altchars: Option<&Bytes>) -> Res<Bytes> {
    let mut out = Vec::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { DIGITS[(n >> (18 - 6 * i)) as usize & 63] } else { b'=' });
        }
    }
    if let Some(other) = alternates(altchars)? {
        swap(&mut out, (b'+', b'/'), other);
    }
    Ok(Bytes::from(out))
}

/// What `binascii.a2b_base64` does: unless strict, anything that is not a
/// digit of base64 is skipped
pub fn b64decode(data: &Bytes, altchars: Option<&Bytes>, strict: bool) -> Res<Bytes> {
    let mut data = data.to_vec();
    if let Some(other) = alternates(altchars)? {
        swap(&mut data, other, (b'+', b'/'));
    }
    if strict && data.first() == Some(&b'=') {
        return Err(base64_error("Leading padding not allowed"));
    }
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 3);
    let (mut place, mut left, mut pads, mut padded) = (0, 0u8, 0, false);
    for (i, c) in data.iter().enumerate() {
        if *c == b'=' {
            if strict && place == 0 {
                return Err(base64_error("Excess padding not allowed"));
            }
            padded = true;
            if place >= 2 {
                pads += 1;
                if place + pads >= 4 {
                    if strict && i + 1 < data.len() {
                        return Err(base64_error("Excess data after padding"));
                    }
                    return Ok(Bytes::from(out));
                }
            }
            continue;
        }
        let Some(value) = DIGITS.iter().position(|d| d == c).map(|v| v as u8) else {
            if strict {
                return Err(base64_error("Only base64 data is allowed"));
            }
            continue;
        };
        if strict && padded {
            return Err(base64_error("Discontinuous padding not allowed"));
        }
        pads = 0;
        match place {
            0 => left = value,
            1 => {
                out.push(left << 2 | value >> 4);
                left = value & 0x0f;
            }
            2 => {
                out.push(left << 4 | value >> 2);
                left = value & 0x03;
            }
            _ => out.push(left << 6 | value),
        }
        place = (place + 1) % 4;
    }
    match place {
        0 => Ok(Bytes::from(out)),
        1 => {
            let count = out.len() / 3 * 4 + 1;
            Err(base64_error(&format!("Invalid base64-encoded string: number of data characters ({count}) cannot be 1 more than a multiple of 4")))
        }
        _ => Err(base64_error("Incorrect padding")),
    }
}

/// A `str` given to a decoder has to be ASCII
pub fn ascii_text(text: &Str) -> Res<Bytes> {
    if !text.is_ascii() {
        return Err(Exc::new("ValueError", "string argument should contain only ASCII characters"));
    }
    Ok(Bytes::from(text.as_bytes()))
}

/// The same when the type is only known at run time
pub fn encoded(value: &Value) -> Res<Bytes> {
    match value {
        Value::Bytes(data) => Ok(data.clone()),
        Value::Str(text) => ascii_text(text),
        other => {
            let text = format!("argument should be a bytes-like object or ASCII string, not '{}'", other.type_name());
            Err(Exc::new("TypeError", &text))
        }
    }
}

// -------------------------------------------------------------- struct ----

/// What `unpack` gives for one item of a format
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Item {
    Int,
    Bool,
    Float,
    Bytes,
}

struct Part {
    code: u8,
    offset: usize,
    size: usize,
}

impl Part {
    fn item(&self) -> Item {
        match self.code {
            b'c' | b's' | b'p' => Item::Bytes,
            b'?' => Item::Bool,
            b'e' | b'f' | b'd' => Item::Float,
            _ => Item::Int,
        }
    }
    fn signed(&self) -> bool {
        matches!(self.code, b'b' | b'h' | b'i' | b'l' | b'q' | b'n')
    }
}

struct Layout {
    parts: Vec<Part>,
    size: usize,
    big: bool,
    native: bool,
}

fn struct_error(text: &str) -> Exc {
    Exc::new("struct.error", text)
}

/// The size of one code and, in native mode, where it may start
fn code_size(code: u8, native: bool) -> Option<(usize, usize)> {
    use std::mem::{align_of, size_of};
    use std::os::raw::{c_int, c_long, c_longlong, c_short};
    let own = |size: usize, align: usize| Some(if native { (size, align) } else { (size, 1) });
    match code {
        b'x' | b'c' | b'b' | b'B' | b's' | b'p' | b'?' => Some((1, 1)),
        b'h' | b'H' => own(size_of::<c_short>(), align_of::<c_short>()),
        b'i' | b'I' => own(size_of::<c_int>(), align_of::<c_int>()),
        b'l' | b'L' if native => own(size_of::<c_long>(), align_of::<c_long>()),
        b'l' | b'L' => Some((4, 1)),
        b'q' | b'Q' => own(size_of::<c_longlong>(), align_of::<c_longlong>()),
        b'n' | b'N' | b'P' if native => own(size_of::<usize>(), align_of::<usize>()),
        b'e' => own(2, 2),
        b'f' => own(4, align_of::<f32>()),
        b'd' => own(8, align_of::<f64>()),
        _ => None,
    }
}

fn layout(format: &str) -> Res<Layout> {
    let mut rest = format.as_bytes();
    let (mut native, mut big) = (true, cfg!(target_endian = "big"));
    match rest.first() {
        Some(b'<') => (native, big) = (false, false),
        Some(b'>' | b'!') => (native, big) = (false, true),
        Some(b'=') => native = false,
        Some(b'@') => {}
        _ => rest = &format.as_bytes()[..0],
    }
    let start = if rest.is_empty() { 0 } else { 1 };
    let mut codes = format.bytes().skip(start);
    let (mut parts, mut size) = (Vec::new(), 0usize);
    let too_long = || struct_error("total struct size too long");
    while let Some(mut code) = codes.next() {
        if code.is_ascii_whitespace() || code == 11 {
            continue;
        }
        let mut count = None;
        while code.is_ascii_digit() {
            let n = count.unwrap_or(0usize).saturating_mul(10).saturating_add(usize::from(code - b'0'));
            count = Some(n);
            code = codes.next().ok_or_else(|| struct_error("repeat count given without format specifier"))?;
        }
        let (width, align) = code_size(code, native).ok_or_else(|| struct_error("bad char in struct format"))?;
        let count = count.unwrap_or(1);
        size = size.div_ceil(align) * align;
        let total = width.checked_mul(count).filter(|n| *n <= 1 << 24).ok_or_else(too_long)?;
        match code {
            b'x' => {}
            b's' | b'p' => parts.push(Part { code, offset: size, size: count }),
            _ => parts.extend((0..count).map(|i| Part { code, offset: size + i * width, size: width })),
        }
        size += total;
        if size > 1 << 24 {
            return Err(too_long());
        }
    }
    Ok(Layout { parts, size, big, native })
}

/// What each value of a format is, for the converter
pub fn items(format: &str) -> Res<Vec<Item>> {
    Ok(layout(format)?.parts.iter().map(Part::item).collect())
}

pub fn calcsize(format: &str) -> Res<i64> {
    Ok(layout(format)?.size as i64)
}

fn put_whole(part: &Part, value: &Value, native: bool, out: &mut [u8]) -> Res<()> {
    let n = value.whole().ok_or_else(|| struct_error("required argument is not an integer"))?;
    if part.code == b'P' && n < 0 {
        out.copy_from_slice(&n.to_le_bytes()[..part.size]);
        return Ok(());
    }
    let bits = part.size as u32 * 8;
    let (low, high): (i128, i128) = if part.signed() {
        (-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1)
    } else {
        (0, (1i128 << bits) - 1)
    };
    if i128::from(n) < low || i128::from(n) > high {
        if native && matches!(part.code, b'n' | b'N') {
            return Err(struct_error("argument out of range"));
        }
        let code = part.code as char;
        return Err(struct_error(&format!("'{code}' format requires {low} <= number <= {high}")));
    }
    out.copy_from_slice(&n.to_le_bytes()[..part.size]);
    Ok(())
}

/// A 16-bit float, rounded as Python rounds it. None where it is too large
fn half_from(x: f64) -> Option<u16> {
    let sign = if x.is_sign_negative() { 0x8000 } else { 0 };
    let size = x.abs();
    let bits = if x.is_nan() {
        0x7e00
    } else if x.is_infinite() {
        0x7c00
    } else if size < 2f64.powi(-14) {
        (size * 2f64.powi(24)).round_ties_even() as u32
    } else {
        let power = (size.to_bits() >> 52) as i32 - 1023;
        let part = (size / 2f64.powi(power.min(1000)) * 1024.0).round_ties_even() as u32;
        let bits = ((power + 14) as u32 * 1024).saturating_add(part);
        if bits >= 0x7c00 {
            return None;
        }
        bits
    };
    Some(sign | bits as u16)
}

fn half_to(half: u16) -> f64 {
    let part = f64::from(half & 0x3ff);
    let size = match half >> 10 & 0x1f {
        0 => part * 2f64.powi(-24),
        31 if part == 0.0 => f64::INFINITY,
        31 => f64::NAN,
        power => (1.0 + part / 1024.0) * 2f64.powi(i32::from(power) - 15),
    };
    if half & 0x8000 == 0 { size } else { -size }
}

fn put_float(part: &Part, value: &Value, native: bool, out: &mut [u8]) -> Res<()> {
    let x = value.number().ok_or_else(|| struct_error("required argument is not a float"))?;
    if part.size == 8 {
        out.copy_from_slice(&x.to_bits().to_le_bytes());
        return Ok(());
    }
    if part.size == 2 {
        let half = half_from(x).ok_or_else(|| Exc::new("OverflowError", "float too large to pack with e format"))?;
        out.copy_from_slice(&half.to_le_bytes());
        return Ok(());
    }
    let short = x as f32;
    if !native && x.is_finite() && short.is_infinite() {
        return Err(Exc::new("OverflowError", "float too large to pack with f format"));
    }
    out.copy_from_slice(&short.to_bits().to_le_bytes());
    Ok(())
}

pub fn pack(format: &str, values: Vec<Value>) -> Res<Bytes> {
    let layout = layout(format)?;
    if values.len() != layout.parts.len() {
        let text = format!("pack expected {} items for packing (got {})", layout.parts.len(), values.len());
        return Err(struct_error(&text));
    }
    let mut data = vec![0u8; layout.size];
    for (part, value) in layout.parts.iter().zip(&values) {
        let out = &mut data[part.offset..part.offset + part.size];
        match (part.code, value) {
            (b'c', Value::Bytes(one)) if one.len() == 1 => out.copy_from_slice(one),
            (b'c', _) => return Err(struct_error("char format requires a bytes object of length 1")),
            (b's', Value::Bytes(all)) => {
                let n = all.len().min(out.len());
                out[..n].copy_from_slice(&all[..n]);
            }
            (b's', _) => return Err(struct_error("argument for 's' must be a bytes object")),
            // the first byte says how many follow
            (b'p', Value::Bytes(all)) => {
                let n = all.len().min(out.len().saturating_sub(1));
                if let Some((first, rest)) = out.split_first_mut() {
                    *first = n.min(255) as u8;
                    rest[..n].copy_from_slice(&all[..n]);
                }
            }
            (b'p', _) => return Err(struct_error("argument for 'p' must be a bytes object")),
            (b'?', _) => out[0] = u8::from(value.truthy()),
            (b'e' | b'f' | b'd', _) => put_float(part, value, layout.native, out)?,
            _ => put_whole(part, value, layout.native, out)?,
        }
        if layout.big && !matches!(part.code, b'c' | b's' | b'p') {
            out.reverse();
        }
    }
    Ok(Bytes::from(data))
}

fn read(layout: &Layout, data: &[u8]) -> Res<Vec<Value>> {
    let one = |part: &Part| -> Res<Value> {
        let raw = &data[part.offset..part.offset + part.size];
        if part.code == b'p' {
            let rest = raw.get(1..).unwrap_or_default();
            let n = raw.first().map_or(0, |n| usize::from(*n)).min(rest.len());
            return Ok(Value::Bytes(Bytes::from(&rest[..n])));
        }
        if part.item() == Item::Bytes {
            return Ok(Value::Bytes(Bytes::from(raw)));
        }
        let mut wide = [0u8; 8];
        wide[..raw.len()].copy_from_slice(raw);
        if layout.big {
            wide[..raw.len()].reverse();
        }
        let bits = u64::from_le_bytes(wide);
        Ok(match part.item() {
            Item::Bool => Value::Bool(bits != 0),
            Item::Float if part.size == 2 => Value::Float(half_to(bits as u16)),
            Item::Float if part.size == 4 => Value::Float(f64::from(f32::from_bits(bits as u32))),
            Item::Float => Value::Float(f64::from_bits(bits)),
            _ if part.signed() => {
                let shift = 64 - part.size as u32 * 8;
                Value::Int((bits << shift) as i64 >> shift)
            }
            _ => Value::Int(i64::try_from(bits).map_err(|_| Exc::new("OverflowError", "an unsigned 64-bit number is too large"))?),
        })
    };
    layout.parts.iter().map(one).collect()
}

pub fn unpack(format: &str, data: &Bytes) -> Res<Vec<Value>> {
    let layout = layout(format)?;
    if data.len() != layout.size {
        return Err(struct_error(&format!("unpack requires a buffer of {} bytes", layout.size)));
    }
    read(&layout, data)
}

/// The records of `iter_unpack`, which the data has to hold a whole number of
pub fn iter_unpack(format: &str, data: &Bytes) -> Res<Vec<Vec<Value>>> {
    let layout = layout(format)?;
    if layout.size == 0 {
        return Err(struct_error("cannot iteratively unpack with a struct of length 0"));
    }
    if data.len() % layout.size != 0 {
        let text = format!("iterative unpacking requires a buffer of a multiple of {} bytes", layout.size);
        return Err(struct_error(&text));
    }
    data.chunks(layout.size).map(|chunk| read(&layout, chunk)).collect()
}

pub fn unpack_from(format: &str, data: &Bytes, offset: i64) -> Res<Vec<Value>> {
    let layout = layout(format)?;
    let (size, len) = (layout.size as i128, data.len() as i128);
    let mut at = i128::from(offset);
    if at < 0 {
        if at + size > 0 {
            return Err(struct_error(&format!("not enough data to unpack {size} bytes at offset {offset}")));
        }
        if at + len < 0 {
            return Err(struct_error(&format!("offset {offset} out of range for {len}-byte buffer")));
        }
        at += len;
    }
    if len - at < size {
        let need = size + at;
        let text = format!("unpack_from requires a buffer of at least {need} bytes for unpacking {size} bytes at offset {at} (actual buffer size is {len})");
        return Err(struct_error(&text));
    }
    read(&layout, &data[at as usize..])
}
