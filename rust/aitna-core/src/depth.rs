//! How deep a compile may go: the definitions inside each other, and the bytes of the stack.
//!
//! A program can hold an expression of any depth, and a stack that overflows ends the process. So
//! each walk that follows the definitions of a program opens a level here, and is refused in time.

use std::cell::Cell;

thread_local! {
    /// The definitions that the evaluation is inside.
    static NESTED: Cell<usize> = const { Cell::new(0) };
    /// The calls of [`Env::eval`] that are open, and the lowest address that the stack may
    /// reach. The first call sets the address.
    static STACK: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
    static STACK_BUDGET: Cell<usize> = const { Cell::new(6 << 20) };
}

/// How many bytes of stack an evaluation on this thread may use. The default is 6 MiB, for
/// the 8 MiB of a main thread. In wasm the budget is the stack of the module.
pub fn set_stack_budget(bytes: usize) {
    STACK_BUDGET.set(bytes);
}

/// One level of a thread-local count. It ends with the value.
pub(crate) struct Level(fn());

impl Drop for Level {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// One more definition around the evaluation: at most [`crate::vocab::MAX_NESTED`]
/// (`evaluator.py::_nested`). A kept result of a `fn` ([`fn_memo`]) opens no level, so this
/// kernel can accept a chain that the reference refuses.
pub(crate) fn nested() -> Result<Level, String> {
    let n = NESTED.get();
    if n >= crate::vocab::MAX_NESTED {
        return Err(crate::vocab::TOO_NESTED.into());
    }
    NESTED.set(n + 1);
    Ok(Level(|| NESTED.set(NESTED.get() - 1)))
}

/// One more open call of [`Env::eval`], or of a walk that goes through the bodies of the
/// `fn`s. The count of the definitions does not bound the
/// stack: a definition can hold a large expression. A stack overflow ends the process, and
/// in the browser it ends the compiler, so this refuses before it.
#[inline]
pub(crate) fn stack_level() -> Result<Level, String> {
    /// The engine of a browser keeps a second stack, of about 1 MB, that no address
    /// shows. In Chromium 750 calls that each hold a built-in ended it. One expression at
    /// the limit of the parser needs 500.
    const MOST_IN_WASM: usize = 600;
    let mark = 0u8;
    let here = std::hint::black_box(&mark) as *const u8 as usize;
    let (open, mut low) = STACK.get();
    if open == 0 {
        // the stack of a wasm module starts at address 0
        low = if cfg!(target_arch = "wasm32") { 1 << 20 } else { here.saturating_sub(STACK_BUDGET.get()) };
    }
    if here < low || (cfg!(target_arch = "wasm32") && open >= MOST_IN_WASM) {
        return Err(crate::vocab::TOO_LARGE.into());
    }
    STACK.set((open + 1, low));
    Ok(Level(|| {
        let (open, low) = STACK.get();
        STACK.set((open - 1, low));
    }))
}
