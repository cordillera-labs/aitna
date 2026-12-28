//! One memo for many compiles of one program.
//!
//! A bake of a coupled channel compiles the asset once for each key, and each
//! compile differs in the value of ONE param. Most parts do not read that param: a
//! hinge of the mechanism library gets a new angle and keeps its sizes. Inside
//! [`with`], a `part` statement gives its earlier result again when each param that
//! reaches it has an equal value. That holds at any depth of instances, because a
//! sub-shape is a body with params like the entry shape.
//!
//! - **What a part reads.** [`crate::dof_reach::reached`] is the rule. It follows
//!   each name that a declaration mentions, through the shape and through its file,
//!   and it is conservative: a name too many costs time only.
//! - **The key** holds the shape, its source, its directory and the value of each
//!   param that reaches the part ([`Num::same_repr`]), or the fact that the caller
//!   binds none. The default of such a param is then the same expression, over
//!   params that are in the key too.
//! - **An error** is not kept, and neither is a compile that collects instance
//!   records: the records are an effect of the evaluation.
//! - **The material tokens** of a kept part are those of its first evaluation
//!   ([`crate::eval::MidScope`]). So [`with`] serves callers that read the joints
//!   and the solids. A caller that reads the finishes must not use it.
//!
//! The imported modules are kept too, for the time of the scope.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::ast::{NamedTag, Stmt, StmtKind};
use crate::exactnum::Num;
use crate::modules::Module;

/// How many results one part statement keeps. The copies of an array can bind as
/// many values as it has copies.
const PER_PART: usize = 32;

/// `(shape, hash of the source, directory)`.
type BodyKey = (String, u64, Option<PathBuf>);

/// The params that reach each part of one body.
type Reach = HashMap<String, Vec<String>>;

/// The results of one part statement, the last used one first.
type Entries<T> = Vec<(Vec<Option<Num>>, T)>;

struct Memo {
    reach: HashMap<BodyKey, Rc<Reach>>,
    parts: HashMap<(BodyKey, String), Entries<Rc<dyn std::any::Any>>>,
    modules: HashMap<PathBuf, Rc<Module>>,
}

thread_local! {
    static MEMO: RefCell<Option<Memo>> = const { RefCell::new(None) };
}

/// Run `f` with one memo for all its compiles. An inner scope joins the outer one.
pub(crate) fn with<R>(f: impl FnOnce() -> R) -> R {
    struct Close(bool);
    impl Drop for Close {
        fn drop(&mut self) {
            if self.0 {
                MEMO.with(|m| m.borrow_mut().take());
            }
        }
    }
    let opened = MEMO.with(|m| {
        let mut m = m.borrow_mut();
        let new = m.is_none();
        if new {
            *m = Some(Memo { reach: HashMap::new(), parts: HashMap::new(), modules: HashMap::new() });
        }
        new
    });
    let _close = Close(opened);
    f()
}

/// The modules that the scope loaded. Give them back with [`put_modules`].
pub(crate) fn take_modules() -> HashMap<PathBuf, Rc<Module>> {
    MEMO.with(|m| m.borrow_mut().as_mut().map(|m| std::mem::take(&mut m.modules))).unwrap_or_default()
}

pub(crate) fn put_modules(modules: HashMap<PathBuf, Rc<Module>>) {
    MEMO.with(|m| {
        if let Some(m) = m.borrow_mut().as_mut() {
            m.modules = modules;
        }
    });
}

/// The memo as one compile of one body reads it.
pub(crate) struct Body<'a> {
    key: BodyKey,
    reach: Rc<Reach>,
    binding: &'a HashMap<String, Num>,
}

impl<'a> Body<'a> {
    /// `None` outside [`with`], and in a compile that collects instance records.
    pub(crate) fn enter(
        shape: &str,
        body: &[Stmt],
        src: &str,
        program: &[Stmt],
        base_dir: Option<&Path>,
        binding: &'a HashMap<String, Num>,
    ) -> Option<Body<'a>> {
        if crate::instance_records::active() || MEMO.with(|m| m.borrow().is_none()) {
            return None;
        }
        let mut h = DefaultHasher::new();
        src.hash(&mut h);
        let key = (shape.to_string(), h.finish(), base_dir.map(Path::to_path_buf));
        let known = MEMO.with(|m| m.borrow().as_ref()?.reach.get(&key).cloned());
        let reach = known.unwrap_or_else(|| {
            let r = Rc::new(reach(body, program));
            MEMO.with(|m| m.borrow_mut().as_mut().map(|m| m.reach.insert(key.clone(), r.clone())));
            r
        });
        Some(Body { key, reach, binding })
    }

    fn values(&self, part: &str) -> Option<Vec<Option<Num>>> {
        Some(self.reach.get(part)?.iter().map(|p| self.binding.get(p).cloned()).collect())
    }

    /// The kept result of `part` at the values of this compile.
    pub(crate) fn get<T: Clone + 'static>(&self, part: &str) -> Option<T> {
        let at = self.values(part)?;
        MEMO.with(|m| {
            let mut m = m.borrow_mut();
            let kept = m.as_mut()?.parts.get_mut(&(self.key.clone(), part.to_string()))?;
            let i = kept.iter().position(|(k, _)| {
                k.iter().zip(&at).all(|(a, b)| match (a, b) {
                    (Some(a), Some(b)) => a.same_repr(b),
                    (None, None) => true,
                    _ => false,
                })
            })?;
            kept[..=i].rotate_right(1);
            kept[0].1.downcast_ref::<T>().cloned()
        })
    }

    pub(crate) fn put<T: 'static>(&self, part: &str, value: T) {
        let Some(at) = self.values(part) else { return };
        MEMO.with(|m| {
            if let Some(m) = m.borrow_mut().as_mut() {
                let kept = m.parts.entry((self.key.clone(), part.to_string())).or_default();
                kept.truncate(PER_PART - 1);
                kept.insert(0, (at, Rc::new(value)));
            }
        });
    }
}

fn reach(body: &[Stmt], program: &[Stmt]) -> Reach {
    let mut out: Reach = HashMap::new();
    let mut twice: HashSet<&str> = HashSet::new();
    for st in body {
        if let StmtKind::Named { tag: NamedTag::Part, name, .. } = &st.kind {
            if out.insert(name.clone(), Vec::new()).is_some() {
                twice.insert(name);
            }
        }
    }
    // two parts of one name have one key
    out.retain(|name, _| !twice.contains(name.as_str()));
    for st in body {
        if let StmtKind::Param { name: p, .. } = &st.kind {
            let reached = crate::dof_reach::reached(body, program, p);
            for (_, params) in out.iter_mut().filter(|(part, _)| reached.contains(*part)) {
                params.push(p.clone());
            }
        }
    }
    out
}
