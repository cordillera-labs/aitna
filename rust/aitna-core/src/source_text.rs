//! The line and the column of a byte of a source text.
//!
//! A compile asks for thousands of places in one text, and a comparison of a large text with the
//! kept ones costs more than the answer. So an address stands for a text, but only while the
//! text cannot go away:
//!
//! - [`hold`] borrows a text. While its guard lives, no other text can have that address.
//! - A kept [`Lines`] owns its copy, so the address of the copy is good while the entry is there.
//!
//! Any other text is compared in full. So no answer comes from the lines of a text that is gone.

use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

/// A source text and the byte offset at which each of its lines starts.
struct Lines {
    src: Rc<str>,
    starts: Vec<usize>,
}

impl Lines {
    fn new(src: &str) -> Lines {
        let after = |(i, b): (usize, u8)| (b == b'\n').then_some(i + 1);
        let starts = std::iter::once(0).chain(src.bytes().enumerate().filter_map(after)).collect();
        Lines { src: Rc::from(src), starts }
    }

    fn linecol(&self, byte: u32) -> (i64, i64) {
        let byte = (byte as usize).min(self.src.len());
        let line = self.starts.partition_point(|s| *s <= byte);
        // each byte that starts a codepoint is one column
        let cols = self.src.as_bytes()[self.starts[line - 1]..byte].iter().filter(|b| (**b & 0xC0) != 0x80).count();
        (line as i64, cols as i64 + 1)
    }
}

/// The texts of one compile: the file and its imports.
const KEPT: usize = 8;

thread_local! {
    static LINES: RefCell<Vec<Rc<Lines>>> = const { RefCell::new(Vec::new()) };
    /// The texts of the live guards of [`hold`], the innermost last.
    static HELD: RefCell<Vec<(Address, Rc<Lines>)>> = const { RefCell::new(Vec::new()) };
}

type Address = (*const u8, usize);

fn address(src: &str) -> Address {
    (src.as_ptr(), src.len())
}

/// The lines of `src`. The text in use stays at the front, and the last one makes room.
fn lines_of(src: &str) -> Rc<Lines> {
    let at = address(src);
    if let Some(l) = HELD.with(|h| h.borrow().iter().rev().find(|(a, _)| *a == at).map(|(_, l)| l.clone())) {
        return l;
    }
    LINES.with(|l| {
        let mut l = l.borrow_mut();
        let own = l.iter().position(|e| address(&e.src) == at);
        let i = own.or_else(|| l.iter().position(|e| *e.src == *src)).unwrap_or_else(|| {
            l.truncate(KEPT - 1);
            l.push(Rc::new(Lines::new(src)));
            l.len() - 1
        });
        l.swap(0, i);
        l[0].clone()
    })
}

/// The place of [`crate::compile::byte_to_linecol`].
pub(crate) fn linecol(src: &str, byte: u32) -> (i64, i64) {
    lines_of(src).linecol(byte)
}

/// `src` in memory that a scope can keep, with no copy for a text that is known here.
pub(crate) fn shared(src: &str) -> Rc<str> {
    lines_of(src).src.clone()
}

/// The guard of [`hold`]. It borrows the text, so the text is there while the guard is.
pub(crate) struct Held<'a>(PhantomData<&'a str>);

/// Let the address of `src` stand for the text until the guard goes.
pub(crate) fn hold(src: &str) -> Held<'_> {
    let lines = lines_of(src);
    HELD.with(|h| h.borrow_mut().push((address(src), lines)));
    Held(PhantomData)
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        HELD.with(|h| h.borrow_mut().pop());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One buffer, so each text has the address of the one before it.
    #[test]
    fn an_address_does_not_stand_for_a_text_that_is_gone() {
        let mut buffer = String::from("a\nb\nc");
        let at = address(&buffer);
        {
            let _text = hold(&buffer);
            assert_eq!(linecol(&buffer, 4), (3, 1));
        }
        buffer.clear();
        buffer.push_str("abcd\n");
        assert_eq!(address(&buffer), at, "the test needs one address");
        assert_eq!(linecol(&buffer, 4), (1, 5));
        assert!(HELD.with(|h| h.borrow().is_empty()));
    }

    #[test]
    fn a_text_inside_another_keeps_its_own_lines() {
        let (outer, inner) = (String::from("x\ny\nz"), String::from("xxxxx"));
        let _a = hold(&outer);
        {
            let _b = hold(&inner);
            let _c = hold(&outer);
            assert_eq!((linecol(&inner, 4), linecol(&outer, 4)), ((1, 5), (3, 1)));
        }
        assert_eq!((linecol(&inner, 4), linecol(&outer, 4)), ((1, 5), (3, 1)));
        // the copy that a scope keeps has the same lines
        let kept = shared(&outer);
        assert_eq!((&*kept, linecol(&kept, 4)), (&*outer, (3, 1)));
        // more texts than the store holds
        let many: Vec<String> = (0..2 * KEPT).map(|k| "\n".repeat(k) + "z").collect();
        for _ in 0..2 {
            for (k, t) in many.iter().enumerate() {
                assert_eq!(linecol(t, k as u32), (k as i64 + 1, 1));
            }
        }
        assert_eq!(linecol(&kept, 4), (3, 1));
    }
}
