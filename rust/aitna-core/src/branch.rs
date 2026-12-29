//! Which branch did each discontinuous function take?
//!
//! A clip has keys at a fixed rate, and a player joins two keys with a line. Where a
//! driven DOF jumps between two keys (`mod(drive, 1)` returns to 0), that line is a
//! motion that the asset does not have. The exporter must find the jump
//! ([`crate::anim`], `find_jumps`), and it must not take a fast motion for one.
//!
//! So the evaluator notes a number for each function that can jump: the quotient of
//! a `mod`, the integer of a `floor` or a `ceil`, the sheet of an `atan2` or a `tan`,
//! the answer of a comparison. The notes of one evaluation make its SIGNATURE. Every
//! other function is continuous, so two keys with one signature have no jump between
//! them. `hash` and `rand` are not noted: they are noise, not a branch.
//!
//! The recorder is off unless [`record`] runs, and a note then costs one read.

use std::cell::RefCell;

struct Recorder {
    /// The lane that the notes go to.
    lane: usize,
    /// The lane of the notes that belong to no lane.
    home: usize,
    signatures: Vec<u64>,
}

thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

/// The FNV-1a start value: the signature of an evaluation with no notes.
const EMPTY: u64 = 0xcbf2_9ce4_8422_2325;

/// Run `f` and return `lanes + 1` signatures beside its result: one for each lane
/// ([`lane`]), and then the one of everything outside the lanes. With lanes, a memo
/// answers outside them ([`recording`]), so the last signature is then not complete.
pub fn record<T>(lanes: usize, f: impl FnOnce() -> T) -> (T, Vec<u64>) {
    struct Restore(Option<Recorder>);
    impl Drop for Restore {
        fn drop(&mut self) {
            RECORDER.with(|r| *r.borrow_mut() = self.0.take());
        }
    }
    let new = Recorder { lane: lanes, home: lanes, signatures: vec![EMPTY; lanes + 1] };
    let old = Restore(RECORDER.with(|r| r.borrow_mut().replace(new)));
    let out = f();
    let signatures = RECORDER.with(|r| r.borrow_mut().take()).map_or(Vec::new(), |r| r.signatures);
    drop(old);
    (out, signatures)
}

/// Does somebody read the notes that come now? A memo must not answer then: its answer
/// makes no notes. Where [`record`] has lanes, nobody reads a note outside them. That is
/// the geometry of the shape, and without its memo it can take four times as long.
pub fn recording() -> bool {
    RECORDER.with(|r| r.borrow().as_ref().is_some_and(|r| r.home == 0 || r.lane != r.home))
}

/// Send the notes that follow to lane `k`, or to no lane.
pub fn lane(k: Option<usize>) {
    RECORDER.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            r.lane = k.unwrap_or(r.home);
        }
    });
}

/// Note the branch that a function took. `value` is a whole number.
pub fn note(value: impl FnOnce() -> f64) {
    RECORDER.with(|r| {
        let mut r = r.borrow_mut();
        let Some(Recorder { lane, signatures, .. }) = r.as_mut() else { return };
        if let Some(s) = signatures.get_mut(*lane) {
            // `+ 0.0` makes the two zeros one
            for b in (value() + 0.0).to_bits().to_le_bytes() {
                *s = (*s ^ b as u64).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signature_holds_the_notes_of_its_own_lane() {
        note(|| panic!("nobody records"));
        let ((), s) = record(3, || {
            for (k, v) in [(0, 1.0), (1, 1.0), (2, 2.0)] {
                lane(Some(k));
                note(|| v);
            }
            lane(None);
            note(|| 7.0);
        });
        assert_eq!(s[0], s[1]);
        assert_ne!(s[0], s[2]);
        assert!(s[3] != s[0] && s[3] != EMPTY, "the note outside the lanes");
        assert!(!recording());
    }

    /// The geometry of a shape is outside the lanes, and it needs its memo.
    #[test]
    fn a_memo_answers_outside_the_lanes() {
        record(2, || {
            assert!(!recording());
            lane(Some(1));
            assert!(recording());
            lane(None);
            assert!(!recording());
        });
        record(0, || assert!(recording(), "with no lanes the notes are the signature"));
    }
}
