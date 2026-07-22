//! The Geo expression evaluator — the semantic core of `compile_ir`, a port of
//! the value/geometry half of `aitna/bpy/evaluator.py`. It evaluates an Aitna
//! expression (against a shape's `let`/`part` bindings) to a value; the
//! geometry-valued results are typed [`geo::Geo`] trees identical to the ones
//! the reference evaluator builds (and `ir.py` serializes into the wire).
//!
//! Scope (this pass): the STATIC geometry subset — the primitive builtins, the
//! pipe transforms (move / bevel / extrude / …), boolean set ops, and scalar/
//! vector arithmetic, with `let`/`part` name resolution. This is the part that
//! turns `cube((1.2,1.2,0.4)) |> bevel(0.06)` into the right `Geo` tree; it is
//! validated against the goldens' part geo in `tests/ir_wire.rs`. The assembly-
//! graph harvest (part ordering / ownership / mounts → the `AssetIR` envelope),
//! joints, instancing, and charts are the remaining `compile_ir` layers.
//!
//! Geo trees carry NO source provenance on the wire (the reference `_prov` is a
//! plain attribute, never serialized), so this evaluator reproduces them
//! byte-for-byte — no modulo. Only available with the `serde` feature.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::ast::{Expr, ExprKind, Stmt, StmtKind};
use crate::geo::Geo;
use crate::mat4::Mat4;

/// An evaluated value.
#[derive(Clone, Debug)]
pub enum Val {
    Num(f64),
    /// A tuple/vector of scalars (`(a, b, c)`).
    Vec(Vec<f64>),
    Str(String),
    Geo(Box<Geo>),
}

impl Val {
    /// Coerce to a scalar (reference `float(val)`; a 1-vector is not a scalar).
    fn as_f64(&self) -> Result<f64, String> {
        match self {
            Val::Num(n) => Ok(*n),
            _ => Err(format!("expected a number, got {self:?}")),
        }
    }
    /// `_v3`: a tuple → padded/truncated to 3; a scalar → broadcast to 3.
    fn v3(&self) -> Result<[f64; 3], String> {
        match self {
            Val::Num(n) => Ok([*n, *n, *n]),
            Val::Vec(t) => {
                let g = |i: usize| t.get(i).copied().unwrap_or(0.0);
                Ok([g(0), g(1), g(2)])
            }
            _ => Err(format!("expected a vector, got {self:?}")),
        }
    }
    /// Coerce to a geometry tree (errors on a non-geo value).
    pub fn geo(self) -> Result<Geo, String> {
        match self {
            Val::Geo(g) => Ok(*g),
            other => Err(format!("expected geometry, got {other:?}")),
        }
    }
}

fn vec_json(v: [f64; 3]) -> Value {
    json!([v[0], v[1], v[2]])
}

/// A shape's evaluation environment: `let`/`part` bindings, `param` declarations
/// (resolved to their compile-time binding or default), and a stack of local
/// scopes, with on-demand resolution and memoization (mirrors `Env`).
pub struct Env<'a> {
    defs: HashMap<&'a str, &'a Expr>,
    /// param name → its declared default expression (None = no default → 0).
    params: HashMap<&'a str, Option<&'a Expr>>,
    /// compile-time param binding (empty = every param takes its default).
    binding: HashMap<String, f64>,
    cache: HashMap<String, Val>,
    resolving: Vec<String>,
    locals: Vec<HashMap<String, Val>>,
}

impl<'a> Env<'a> {
    /// Build an environment from a shape body at its default param binding.
    pub fn from_body(body: &'a [Stmt]) -> Env<'a> {
        Env::from_body_with_params(body, HashMap::new())
    }

    /// Build an environment from a shape body with an explicit compile-time param
    /// binding (params absent from `binding` take their declared default).
    pub fn from_body_with_params(body: &'a [Stmt], binding: HashMap<String, f64>) -> Env<'a> {
        let mut defs = HashMap::new();
        let mut params = HashMap::new();
        for st in body {
            match &st.kind {
                StmtKind::Let { name, value, .. } => {
                    defs.insert(name.as_str(), value);
                }
                StmtKind::Named { name, value, .. } => {
                    defs.insert(name.as_str(), value);
                }
                StmtKind::Param { name, default, .. } => {
                    params.insert(name.as_str(), default.as_ref());
                }
                _ => {}
            }
        }
        Env {
            defs,
            params,
            binding,
            cache: HashMap::new(),
            resolving: Vec::new(),
            locals: Vec::new(),
        }
    }

    /// Register the program's TOP-LEVEL `let`/`def` bindings as a file scope (the
    /// reference `_file_scope`), so a shape body can reference a top-level
    /// `let steel = material(…)`. Body bindings keep priority (only fills names
    /// not already defined).
    pub fn add_file_lets(&mut self, program: &'a [Stmt]) {
        for st in program {
            match &st.kind {
                StmtKind::Let { name, value, .. } | StmtKind::Def { name, value } => {
                    self.defs.entry(name.as_str()).or_insert(value);
                }
                _ => {}
            }
        }
    }

    /// Bind a single local (`push`/`pop` a one-name scope) — used to bind a
    /// combinator closure's copy-index `i` while evaluating a copy's args.
    pub fn push_local(&mut self, name: &str, v: Val) {
        let mut sc = HashMap::new();
        sc.insert(name.to_string(), v);
        self.locals.push(sc);
    }
    pub fn pop_local(&mut self) {
        self.locals.pop();
    }

    fn lookup(&mut self, name: &str) -> Result<Val, String> {
        for sc in self.locals.iter().rev() {
            if let Some(v) = sc.get(name) {
                return Ok(v.clone());
            }
        }
        if let Some(n) = self.binding.get(name) {
            return Ok(Val::Num(*n));
        }
        if let Some(v) = self.cache.get(name) {
            return Ok(v.clone());
        }
        if self.params.contains_key(name) {
            return self.resolve_param(name);
        }
        if self.defs.contains_key(name) {
            return self.resolve_def(name);
        }
        if let Some(c) = const_val(name) {
            return Ok(Val::Num(c));
        }
        Err(format!("unbound name '{name}'"))
    }

    /// Resolve a `param` to its default value (the reference `_resolve_def` for a
    /// `ParamStmt`: the binding wins, else the default, else 0).
    fn resolve_param(&mut self, name: &str) -> Result<Val, String> {
        let default = *self.params.get(name).unwrap();
        let v = match default {
            Some(e) => self.eval(e)?,
            None => Val::Num(0.0),
        };
        self.cache.insert(name.to_string(), v.clone());
        Ok(v)
    }

    fn resolve_def(&mut self, name: &str) -> Result<Val, String> {
        if self.resolving.iter().any(|n| n == name) {
            return Err(format!("cyclic definition '{name}'"));
        }
        let expr = *self.defs.get(name).unwrap();
        self.resolving.push(name.to_string());
        let out = self.eval(expr);
        self.resolving.pop();
        let v = out?;
        self.cache.insert(name.to_string(), v.clone());
        Ok(v)
    }

    /// Evaluate an expression.
    pub fn eval(&mut self, e: &Expr) -> Result<Val, String> {
        match &e.kind {
            ExprKind::Num(s) => Ok(Val::Num(parse_num(s)?)),
            ExprKind::Str(s) => Ok(Val::Str(s.clone())),
            ExprKind::Name(id) => self.lookup(id),
            ExprKind::Vec(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(self.eval(it)?.as_f64()?);
                }
                Ok(Val::Vec(out))
            }
            ExprKind::Unary(op, x) => {
                let v = self.eval(x)?;
                match op.as_str() {
                    "-" | "neg" => Ok(Val::Num(-v.as_f64()?)),
                    // ∂/√/boundary are not part of the static geo subset yet.
                    _ => Err(format!("unsupported unary '{op}'")),
                }
            }
            ExprKind::Bin(op, l, r) => self.eval_bin(op, l, r),
            // A range `lo..hi` evaluates to its 2-tuple of bounds (mirrors
            // `evaluator.py::_domain_range` for a literal `A.Range`), so a domain
            // node — a bare `lo..hi` or a name bound to one — reads as `(lo, hi)`.
            ExprKind::Range(lo, hi) => {
                Ok(Val::Vec(vec![self.eval(lo)?.as_f64()?, self.eval(hi)?.as_f64()?]))
            }
            ExprKind::Pipe(l, r) => {
                let subj = self.eval(l)?;
                self.apply_transform(subj, r)
            }
            ExprKind::Call { head, pos, named } => {
                let name = head_name(head)?;
                self.eval_call(name, pos, named)
            }
            other => Err(format!("cannot evaluate {other:?}")),
        }
    }

    fn eval_bin(&mut self, op: &str, l: &Expr, r: &Expr) -> Result<Val, String> {
        // set ops → boolean geo
        let boolean = match op {
            "∪" | "union" => Some("union"),
            "∩" | "intersect" => Some("intersect"),
            "∖" | "difference" => Some("diff"),
            _ => None,
        };
        if let Some(name) = boolean {
            let a = self.eval(l)?.geo()?;
            let b = self.eval(r)?.geo()?;
            return Ok(Val::Geo(Box::new(Geo::Op {
                op: name.to_string(),
                a: Some(Box::new(a)),
                b: Some(Box::new(b)),
            })));
        }
        // scalar/vector arithmetic (num_or_vec)
        let a = self.eval(l)?;
        let b = self.eval(r)?;
        let f: fn(f64, f64) -> f64 = match op {
            "+" => |x, y| x + y,
            "-" => |x, y| x - y,
            "*" => |x, y| x * y,
            "/" => |x, y| x / y,
            _ => return Err(format!("unsupported binary op '{op}'")),
        };
        Ok(num_or_vec(&a, &b, f))
    }

    fn apply_transform(&mut self, subj: Val, right: &Expr) -> Result<Val, String> {
        let (head, pos): (&str, &[Expr]) = match &right.kind {
            ExprKind::Name(id) => (id.as_str(), &[]),
            ExprKind::Call { head, pos, .. } => (head_name(head)?, pos),
            _ => return Err("pipe rhs must be a transform call".into()),
        };
        match head {
            "move" => {
                let v = self.eval(&pos[0])?.v3()?;
                Ok(apply_mat(subj, Mat4::translate(v)))
            }
            "rotx" | "roty" | "rotz" => {
                let a = self.eval(&pos[0])?.as_f64()?;
                let axis = head.chars().last().unwrap();
                Ok(apply_mat(subj, Mat4::rot(axis, a)))
            }
            "rotate" => {
                let a = self.eval(&pos[0])?.as_f64()?;
                let axis = self.eval(&pos[1])?.v3()?;
                Ok(apply_mat(subj, Mat4::axis_angle(axis, a)))
            }
            "scale" => {
                let v = self.eval(&pos[0])?;
                let m = match v {
                    Val::Vec(_) => Mat4::scale(v.v3()?),
                    _ => Mat4::scale_uniform(v.as_f64()?),
                };
                Ok(apply_mat(subj, m))
            }
            "bevel" | "round" => {
                // GLOBAL `bevel r` only (selective edge bevel is a later pass).
                let w = if pos.is_empty() {
                    0.02
                } else {
                    self.eval(&pos[0])?.as_f64()?
                };
                Ok(Val::Geo(Box::new(Geo::Bevel {
                    width: w,
                    child: Some(Box::new(subj.geo()?)),
                    sel: None,
                })))
            }
            "extrude" | "thicken" => {
                let h = self.eval(&pos[0])?.as_f64()?;
                Ok(Val::Geo(Box::new(Geo::Extrude {
                    profile: Some(Box::new(subj.geo()?)),
                    height: h,
                })))
            }
            other => Err(format!("unsupported transform '{other}'")),
        }
    }

    /// A primitive/builtin argument by position or colon-name (`_parg`).
    fn parg(&mut self, pos: &[Expr], named: &[(String, Expr)], i: usize, name: &str) -> Result<Val, String> {
        if i < pos.len() {
            return self.eval(&pos[i]);
        }
        if let Some((_, e)) = named.iter().find(|(k, _)| k == name) {
            return self.eval(e);
        }
        Err(format!("missing argument '{name}'"))
    }

    fn eval_call(
        &mut self,
        head: &str,
        pos: &[Expr],
        named: &[(String, Expr)],
    ) -> Result<Val, String> {
        let prim = |kind: &str, params: Value| {
            Ok(Val::Geo(Box::new(Geo::Prim {
                kind: kind.to_string(),
                params,
            })))
        };
        match head {
            "cube" => {
                let a = self.parg(pos, named, 0, "size")?;
                let [dx, dy, dz] = a.v3().or_else(|_| {
                    let s = a.as_f64()?;
                    Ok::<_, String>([s, s, s])
                })?;
                prim(
                    "box",
                    json!({
                        "min": vec_json([-dx / 2.0, -dy / 2.0, -dz / 2.0]),
                        "max": vec_json([dx / 2.0, dy / 2.0, dz / 2.0]),
                    }),
                )
            }
            "box" => {
                let min = self.parg(pos, named, 0, "min")?.v3()?;
                let max = self.parg(pos, named, 1, "max")?.v3()?;
                prim("box", json!({"min": vec_json(min), "max": vec_json(max)}))
            }
            "cyl" => {
                let r = self.parg(pos, named, 0, "radius")?.as_f64()?;
                let h = self.parg(pos, named, 1, "height")?.as_f64()?;
                prim("cyl", json!({"r": r, "h": h}))
            }
            "cone" => {
                let r0 = self.parg(pos, named, 0, "r_base")?.as_f64()?;
                let h = self.parg(pos, named, 1, "height")?.as_f64()?;
                let r1 = match self.parg(pos, named, 2, "r_top") {
                    Ok(v) => v.as_f64()?,
                    Err(_) => 0.0,
                };
                prim("cone", json!({"r0": r0, "r1": r1, "h": h}))
            }
            "sphere" => {
                let r = self.parg(pos, named, 0, "radius")?.as_f64()?;
                prim("sphere", json!({"r": r}))
            }
            "disc" => {
                let r = self.parg(pos, named, 0, "radius")?.as_f64()?;
                prim("disc", json!({"r": r}))
            }
            "point" => {
                // an anchor point value — a bare 3-vector (`_call_point` = `_v3`).
                let v = self.eval(&pos[0])?.v3()?;
                Ok(Val::Vec(v.to_vec()))
            }
            "prism" => {
                let sides = self.parg(pos, named, 0, "sides")?.as_f64()?;
                let r = self.parg(pos, named, 1, "radius")?.as_f64()?;
                let h = self.parg(pos, named, 2, "height")?.as_f64()?;
                prim(
                    "prism",
                    json!({"sides": sides.round() as i64, "r": r, "h": h}),
                )
            }
            // Scalar math builtins (a coupled DOF like `sin(swing) * 0.4`).
            "sin" => Ok(Val::Num(self.parg(pos, named, 0, "x")?.as_f64()?.sin())),
            "cos" => Ok(Val::Num(self.parg(pos, named, 0, "x")?.as_f64()?.cos())),
            "tan" => Ok(Val::Num(self.parg(pos, named, 0, "x")?.as_f64()?.tan())),
            "abs" => Ok(Val::Num(self.parg(pos, named, 0, "x")?.as_f64()?.abs())),
            "sqrt" => Ok(Val::Num(self.parg(pos, named, 0, "x")?.as_f64()?.sqrt())),
            // A PBR material (`_call_material`): a MaterialDef geo node. Colour
            // channels broadcast a scalar / hold a vec (or a Texture); scalar
            // channels hold a float (or a grayscale Texture); `name` is a string.
            "material" => {
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                let base_color = self.mat_col(g("base_color"), json!([0.72, 0.55, 0.40]))?;
                let metallic = self.mat_scal(g("metallic"), 0.0)?;
                let roughness = self.mat_scal(g("roughness"), 0.5)?;
                let emission = self.mat_col(g("emission"), Value::Null)?;
                let emission_strength = self.mat_num(g("emission_strength"), 1.0)?;
                let transmission = self.mat_num(g("transmission"), 0.0)?;
                let ior = self.mat_num(g("ior"), 1.45)?;
                let alpha = self.mat_num(g("alpha"), 1.0)?;
                let normal = self.mat_tex(g("normal"))?;
                // `flow` is None unless authored (a plain glow); default 0.0 when set.
                let flow = match g("flow") {
                    Some(e) => json!(self.eval(e)?.as_f64()?),
                    None => Value::Null,
                };
                let flow_width = self.mat_num(g("flow_width"), 0.18)?;
                let name = match g("name") {
                    Some(e) => match self.eval(e)? {
                        Val::Str(s) => json!(s),
                        _ => Value::Null,
                    },
                    None => Value::Null,
                };
                Ok(Val::Geo(Box::new(Geo::MaterialDef {
                    base_color,
                    metallic,
                    roughness,
                    emission,
                    emission_strength,
                    transmission,
                    ior,
                    alpha,
                    normal,
                    flow,
                    flow_width,
                    name,
                })))
            }
            // A texture map (`_call_texture`): an image- or pattern-backed
            // `TextureDef`. `pattern` is an ENUM word read literally from the AST
            // (never resolved as a binding). `colors` is a list of rgb triples;
            // `range` an output remap (lo,hi); `pitch` a metric repeat.
            "texture" => {
                let g = |k: &str| named.iter().find(|(n, _)| n == k).map(|(_, e)| e);
                let pattern = match g("pattern") {
                    Some(Expr { kind: ExprKind::Name(id), .. }) => json!(id),
                    _ => Value::Null,
                };
                let image = match g("image") {
                    Some(e) => match self.eval(e)? {
                        Val::Str(s) => json!(s),
                        _ => Value::Null,
                    },
                    None => Value::Null,
                };
                let scale = match g("scale") {
                    Some(e) => self.eval(e)?.as_f64()?,
                    None => 1.0,
                };
                let pitch = match g("pitch") {
                    Some(e) => json!(self.eval(e)?.as_f64()?),
                    None => Value::Null,
                };
                let colors = match g("colors") {
                    Some(Expr { kind: ExprKind::List(items), .. }) => {
                        let mut out = Vec::with_capacity(items.len());
                        for it in items {
                            let c = self.eval(it)?.v3()?;
                            out.push(json!([c[0], c[1], c[2]]));
                        }
                        out
                    }
                    _ => Vec::new(),
                };
                let range = match g("range") {
                    Some(e) => match self.eval(e)? {
                        Val::Vec(t) if t.len() >= 2 => json!([t[0], t[1]]),
                        _ => Value::Null,
                    },
                    None => Value::Null,
                };
                Ok(Val::Geo(Box::new(Geo::TextureDef {
                    image,
                    pattern,
                    scale,
                    colors,
                    range,
                    pitch,
                })))
            }
            other => Err(format!("unsupported builtin '{other}'")),
        }
    }

    /// A material COLOUR channel (`_call_material::col`): a `Texture` rides as its
    /// geo Value, a scalar/vec broadcasts to a 3-vec; absent → `default`.
    fn mat_col(&mut self, e: Option<&Expr>, default: Value) -> Result<Value, String> {
        match e {
            None => Ok(default),
            Some(e) => match self.eval(e)? {
                Val::Geo(g) => serde_json::to_value(&*g).map_err(|x| x.to_string()),
                v => {
                    let a = v.v3()?;
                    Ok(json!([a[0], a[1], a[2]]))
                }
            },
        }
    }
    /// A material SCALAR channel (`::scal`): a float, or a grayscale `Texture`.
    fn mat_scal(&mut self, e: Option<&Expr>, default: f64) -> Result<Value, String> {
        match e {
            None => Ok(json!(default)),
            Some(e) => match self.eval(e)? {
                Val::Geo(g) => serde_json::to_value(&*g).map_err(|x| x.to_string()),
                v => Ok(json!(v.as_f64()?)),
            },
        }
    }
    /// A material float channel (`::num`).
    fn mat_num(&mut self, e: Option<&Expr>, default: f64) -> Result<f64, String> {
        match e {
            None => Ok(default),
            Some(e) => self.eval(e)?.as_f64(),
        }
    }
    /// A material TEXTURE channel (`::tex`): a `Texture` geo Value, else null.
    fn mat_tex(&mut self, e: Option<&Expr>) -> Result<Value, String> {
        match e {
            None => Ok(Value::Null),
            Some(e) => match self.eval(e)? {
                Val::Geo(g) => serde_json::to_value(&*g).map_err(|x| x.to_string()),
                _ => Ok(Value::Null),
            },
        }
    }
}

/// The builtin/transform name of a call head (the static subset only calls bare
/// `Name` heads; a field-access or computed head is out of scope here).
fn head_name(head: &Expr) -> Result<&str, String> {
    match &head.kind {
        ExprKind::Name(id) => Ok(id.as_str()),
        other => Err(format!("unsupported call head {other:?}")),
    }
}

/// Built-in math constants (`vocab.CONSTS` + `BOOLS`), resolved last — a
/// declared name at any scope shadows them.
fn const_val(name: &str) -> Option<f64> {
    use std::f64::consts::PI;
    Some(match name {
        "pi" | "π" => PI,
        "tau" | "τ" => 2.0 * PI,
        "phi" | "φ" => 1.618_033_988_749_895,
        "euler" | "ℯ" => std::f64::consts::E,
        "plastic" => 1.324_717_957_244_746,
        "supergolden" => 1.465_571_231_876_768,
        "varpi" | "ϖ" => 2.622_057_554_292_119_8,
        "true" => 1.0,
        "false" => 0.0,
        _ => return None,
    })
}

fn parse_num(s: &str) -> Result<f64, String> {
    // A `%` literal (`25%`) is 0.25 (ratio); otherwise a plain float.
    if let Some(stripped) = s.strip_suffix('%') {
        return stripped
            .parse::<f64>()
            .map(|n| n / 100.0)
            .map_err(|e| format!("bad number {s:?}: {e}"));
    }
    s.parse::<f64>().map_err(|e| format!("bad number {s:?}: {e}"))
}

/// `_num_or_vec`: broadcast `f` over scalar/vector operands.
fn num_or_vec(a: &Val, b: &Val, f: fn(f64, f64) -> f64) -> Val {
    match (a, b) {
        (Val::Vec(x), Val::Vec(y)) => {
            Val::Vec(x.iter().zip(y).map(|(u, v)| f(*u, *v)).collect())
        }
        (Val::Vec(x), Val::Num(y)) => Val::Vec(x.iter().map(|u| f(*u, *y)).collect()),
        (Val::Num(x), Val::Vec(y)) => Val::Vec(y.iter().map(|v| f(*x, *v)).collect()),
        (Val::Num(x), Val::Num(y)) => Val::Num(f(*x, *y)),
        _ => Val::Num(f64::NAN), // non-numeric arithmetic: unreachable in the static subset
    }
}

/// `_apply_mat` for the static subset: wrap a geometry value in an `Xf`. (Rigged
/// groups / frame / anchor transport are later passes.)
fn apply_mat(subj: Val, mat: Mat4) -> Val {
    match subj {
        Val::Geo(g) => Val::Geo(Box::new(Geo::Xf {
            mat: Box::new(Geo::Mat4 { m: mat.m.to_vec() }),
            child: Some(g),
        })),
        // a bare vector/scalar under a transform is not meaningful geometry here
        other => other,
    }
}
