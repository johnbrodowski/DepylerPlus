//! `heapq`, moving items the same way CPython does so a printed heap matches
use super::*;

fn with<T: Py, R>(heap: &List<T>, work: impl FnOnce(&mut Vec<T>) -> Res<R>) -> Res<R> {
    // taken out while working: comparing may run code that reads the list
    let mut items = std::mem::take(&mut *heap.0.borrow_mut());
    let out = work(&mut items);
    *heap.0.borrow_mut() = items;
    out
}

fn sift_down<T: Py>(heap: &mut [T], start: usize, mut pos: usize) -> Res<()> {
    while pos > start {
        let parent = (pos - 1) >> 1;
        if !lt(&heap[pos], &heap[parent])? {
            break;
        }
        heap.swap(pos, parent);
        pos = parent;
    }
    Ok(())
}

fn sift_up<T: Py>(heap: &mut [T], mut pos: usize) -> Res<()> {
    let (start, end) = (pos, heap.len());
    let mut child = 2 * pos + 1;
    while child < end {
        let right = child + 1;
        if right < end && !lt(&heap[child], &heap[right])? {
            child = right;
        }
        heap.swap(pos, child);
        pos = child;
        child = 2 * pos + 1;
    }
    sift_down(heap, start, pos)
}

fn empty() -> Exc {
    Exc::new("IndexError", "index out of range")
}

pub fn push<T: Py>(heap: &List<T>, item: T) -> Res<()> {
    with(heap, |h| {
        h.push(item);
        let last = h.len() - 1;
        sift_down(h, 0, last)
    })
}

pub fn pop<T: Py>(heap: &List<T>) -> Res<T> {
    with(heap, |h| {
        let last = h.pop().ok_or_else(empty)?;
        if h.is_empty() {
            return Ok(last);
        }
        let top = std::mem::replace(&mut h[0], last);
        sift_up(h, 0)?;
        Ok(top)
    })
}

pub fn replace<T: Py>(heap: &List<T>, item: T) -> Res<T> {
    with(heap, |h| {
        if h.is_empty() {
            return Err(empty());
        }
        let top = std::mem::replace(&mut h[0], item);
        sift_up(h, 0)?;
        Ok(top)
    })
}

pub fn push_pop<T: Py>(heap: &List<T>, item: T) -> Res<T> {
    with(heap, |h| {
        if h.is_empty() || !lt(&h[0], &item)? {
            return Ok(item);
        }
        let top = std::mem::replace(&mut h[0], item);
        sift_up(h, 0)?;
        Ok(top)
    })
}

pub fn heapify<T: Py>(heap: &List<T>) -> Res<()> {
    with(heap, |h| {
        for pos in (0..h.len() / 2).rev() {
            sift_up(h, pos)?;
        }
        Ok(())
    })
}

/// `nsmallest` and `nlargest`: the same as sorting and taking the front
pub fn best<T: Py>(items: Vec<T>, count: i64, largest: bool) -> Res<List<T>> {
    let mut all = sorted(items.into_iter(), largest)?.to_vec();
    all.truncate(count.max(0) as usize);
    Ok(List::new(all))
}
