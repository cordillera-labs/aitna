//! The IR 6.0 wire of exact values (`B-ZFIGHT` Part 2, change 5). The twin of
//! the 6.0 branches of `aitna/ir.py` (`geo_to_json`, `geo_from_json`,
//! `_write_exact`, `_read_exact`, `_mat_from_chain`) and of the wire section of
//! `aitna/exactnum.py`.
//!
//! In memory a geo node holds the LOWERING of each exact field, and the exact
//! value rides in a `$x` side record: [`crate::mat4::XMat`] on a `Mat4`, the
//! wire form of the exact params on a `Prim`, of the height on an `Extrude`
//! and of the angle (in turns) on a `Revolve`. Serde writes `$x` next to the
//! lowering; [`emit`] then rewrites the serialized tree into the 6.0 wire,
//! where the exact value stands in the field's place and a `Mat4` is its
//! chain. [`read`] does the reverse before serde reads a 6.0 wire, so every
//! reader of a geo node keeps reading floats. With the switch OFF no node has
//! a `$x`, and the serialized tree is the 5.x wire unchanged.

use crate::exactnum::{rat_node, Exact};
use crate::mat4::{Factor, Mat4, XMat};
use serde_json::{json, Map, Value};
use std::rc::Rc;

/// One factor of a chain on the wire (`exactnum.py::factor_wire`).
pub fn factor_wire(f: &Factor) -> Value {
    match f {
        Factor::Translate(v) => json!(["translate", v[0].to_wire(), v[1].to_wire(), v[2].to_wire()]),
        Factor::Scale(v) => json!(["scale", v[0].to_wire(), v[1].to_wire(), v[2].to_wire()]),
        Factor::Rot(axis, t) => json!(["rot", axis.to_string(), ["turns", rat_node(t)]]),
        Factor::AxisAngle(v, t) => json!([
            "axis_angle",
            v[0].to_wire(),
            v[1].to_wire(),
            v[2].to_wire(),
            ["turns", rat_node(t)]
        ]),
        Factor::Mat(e) => {
            let mut out = vec![json!("mat")];
            out.extend(e.iter().map(Exact::to_wire));
            Value::Array(out)
        }
    }
}

fn turns_of_wire(n: &Value) -> Result<num_rational::BigRational, String> {
    let bad = || format!("a factor angle is [\"turns\", [\"rat\", t]], got {n}");
    let a = n.as_array().ok_or_else(bad)?;
    if a.len() != 2 || a[0] != "turns" {
        return Err(bad());
    }
    let r = a[1].as_array().filter(|r| r.len() == 2 && r[0] == "rat").ok_or_else(bad)?;
    crate::exact::parse_rat(r[1].as_str().ok_or_else(bad)?).map_err(|e| e.0)
}

fn exact3(a: &[Value]) -> Result<[Exact; 3], String> {
    Ok([Exact::from_wire(&a[0])?, Exact::from_wire(&a[1])?, Exact::from_wire(&a[2])?])
}

/// One wire factor as the exact matrix it denotes.
fn factor_mat(n: &Value) -> Result<Mat4, String> {
    let a = n.as_array().filter(|a| !a.is_empty()).ok_or_else(|| format!("malformed Mat4 factor {n}"))?;
    let k = a[0].as_str().ok_or_else(|| format!("malformed Mat4 factor {n}"))?;
    let m = match (k, a.len()) {
        ("translate", 4) => Some(Mat4::translate_x(exact3(&a[1..4])?)),
        ("scale", 4) => Some(Mat4::scale_x(exact3(&a[1..4])?)),
        ("rot", 3) => {
            let axis = match a[1].as_str() {
                Some("x") => 'x',
                Some("y") => 'y',
                Some("z") => 'z',
                _ => return Err(format!("malformed Mat4 factor {n}")),
            };
            Mat4::rot_x(axis, &turns_of_wire(&a[2])?)
        }
        ("axis_angle", 5) => Mat4::axis_angle_x(exact3(&a[1..4])?, &turns_of_wire(&a[4])?),
        ("mat", 13) => {
            let mut e = a[1..].iter().map(Exact::from_wire).collect::<Result<Vec<_>, _>>()?;
            let ops = vec![Factor::Mat(e.clone())];
            e.extend([Exact::zero(), Exact::zero(), Exact::zero(), Exact::one()]);
            Some(Mat4::exact(e, ops))
        }
        _ => return Err(format!("malformed Mat4 factor {n}")),
    };
    m.ok_or_else(|| format!("geo_from_json: a Mat4 factor {n} is not exact"))
}

/// The exact `Mat4` of a 6.0 chain: the product of its factors, in order,
/// lowered once (`ir.py::_mat_from_chain`).
pub fn mat_from_chain(chain: &Value) -> Result<Mat4, String> {
    let items = chain.as_array().ok_or("a Mat4 chain is a list")?;
    let mut out = crate::ir6::forced(true, Mat4::ident);
    for n in items {
        out = out.matmul(&factor_mat(n)?);
        if out.x.is_none() {
            return Err("geo_from_json: a Mat4 chain left the exact scope".into());
        }
    }
    Ok(out)
}

/// The chain of an exact matrix on the wire.
pub fn chain_wire(x: &XMat) -> Value {
    Value::Array(x.ops.iter().map(factor_wire).collect())
}

/// Serde for the `$x` record of `Geo::Mat4`: the chain on the wire.
pub mod xmat_serde {
    use super::*;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(x: &Option<Rc<XMat>>, s: S) -> Result<S::Ok, S::Error> {
        match x {
            Some(x) => serde::Serialize::serialize(&chain_wire(x), s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Rc<XMat>>, D::Error> {
        let v: Option<Value> = Option::deserialize(d)?;
        match v {
            None | Some(Value::Null) => Ok(None),
            Some(chain) => mat_from_chain(&chain).map(|m| m.x).map_err(serde::de::Error::custom),
        }
    }
}

/// True when a JSON value is an exact expression (a list headed by a node name).
pub fn is_wire_exact(v: &Value) -> bool {
    matches!(v.as_array().and_then(|a| a.first()), Some(Value::String(_)))
}

/// `(lowering, exact)` of a Prim param read from a 6.0 wire
/// (`exactnum.py::param_from_wire`).
fn param_from_wire(v: &Value) -> Result<(Value, bool), String> {
    if is_wire_exact(v) {
        return Ok((json!(Exact::from_wire(v)?.lower()), true));
    }
    if let Value::Array(items) = v {
        let mut low = Vec::with_capacity(items.len());
        let mut any = false;
        for c in items {
            let (l, x) = param_from_wire(c)?;
            any |= x;
            low.push(l);
        }
        return Ok((Value::Array(low), any));
    }
    Ok((v.clone(), false))
}

/// Rewrite a serialized asset into the 6.0 wire, in place (see the module doc).
pub fn emit(v: &mut Value) {
    let mut stack: Vec<&mut Value> = vec![v];
    while let Some(n) = stack.pop() {
        match n {
            Value::Object(o) => {
                if let Some(x) = o.remove("$x") {
                    match o.get("$").and_then(Value::as_str) {
                        Some("Mat4") => {
                            o.remove("m");
                            o.insert("x".into(), x);
                        }
                        Some("Prim") => {
                            if let (Some(Value::Object(params)), Value::Object(xs)) = (o.get_mut("params"), x) {
                                for (k, e) in xs {
                                    params.insert(k, e);
                                }
                            }
                        }
                        Some("Extrude") => {
                            o.insert("height".into(), x);
                        }
                        Some("Revolve") => {
                            o.insert("angle".into(), x);
                        }
                        _ => {}
                    }
                }
                for (_, c) in o.iter_mut() {
                    stack.push(c);
                }
            }
            Value::Array(a) => {
                // an exact expression holds no object, so walking it is harmless;
                // a tagged tuple (a finish `target`) also starts with a string
                for c in a.iter_mut() {
                    stack.push(c);
                }
            }
            _ => {}
        }
    }
}

/// Rewrite a 6.0 wire into the in-memory form serde reads (see the module
/// doc), in place.
pub fn read(v: &mut Value) -> Result<(), String> {
    let mut stack: Vec<&mut Value> = vec![v];
    while let Some(n) = stack.pop() {
        match n {
            Value::Object(o) => {
                match o.get("$").and_then(Value::as_str) {
                    Some("Mat4") => {
                        if let Some(chain) = o.remove("x") {
                            let m = mat_from_chain(&chain)?;
                            o.insert("m".into(), json!(m.m.to_vec()));
                            o.insert("$x".into(), chain);
                        }
                    }
                    Some("Prim") => {
                        if let Some(Value::Object(params)) = o.get_mut("params") {
                            let mut xs = Map::new();
                            for (k, pv) in params.iter_mut() {
                                let (low, exact) = param_from_wire(pv)?;
                                if exact {
                                    xs.insert(k.clone(), std::mem::replace(pv, low));
                                }
                            }
                            if !xs.is_empty() {
                                o.insert("$x".into(), Value::Object(xs));
                            }
                        }
                    }
                    Some(tag @ ("Extrude" | "Revolve")) => {
                        let name = if tag == "Extrude" { "height" } else { "angle" };
                        if let Some(val) = o.get(name).filter(|v| is_wire_exact(v)).cloned() {
                            o.insert(name.into(), json!(Exact::from_wire(&val)?.lower()));
                            o.insert("$x".into(), val);
                        }
                    }
                    _ => {}
                }
                for (k, c) in o.iter_mut() {
                    if k != "$x" {
                        stack.push(c);
                    }
                }
            }
            Value::Array(a) => {
                // an exact expression holds no object, so walking it is harmless;
                // a tagged tuple (a finish `target`) also starts with a string
                for c in a.iter_mut() {
                    stack.push(c);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The 6.0 wire form of an exact scalar param (`angle`: an exact turn), or
/// `None` when it is INEXACT (`exactnum.py::param_wire_value`).
pub fn px_num(n: &crate::exactnum::Num, angle: bool) -> Option<Value> {
    let e = n.ex()?;
    Some(if angle { crate::exactnum::angle_wire(e) } else { e.to_wire() })
}

/// The 6.0 wire form of a vector param whose every component is exact.
pub fn px_vec(v: &[crate::exactnum::Num]) -> Option<Value> {
    v.iter().map(|n| px_num(n, false)).collect::<Option<Vec<_>>>().map(Value::Array)
}

/// A Prim's `$x` record from its exact params, or `None` when no param is
/// exact (always `None` with the IR 6.0 switch OFF).
pub fn prim_x(entries: Vec<(&str, Option<Value>)>) -> Option<Value> {
    if !crate::ir6::enabled() {
        return None;
    }
    let m: Map<String, Value> = entries
        .into_iter()
        .filter_map(|(k, v)| v.map(|v| (k.to_string(), v)))
        .collect();
    if m.is_empty() {
        None
    } else {
        Some(Value::Object(m))
    }
}
