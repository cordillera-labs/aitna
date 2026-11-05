//! Experimental authored `deform part with:weights(...)` lowering.
//!
//! A binding is a continuous REST-space value, not vertex-index weights.
//! This deliberately small expression grammar is the first source→IR seam;
//! the syntax remains experimental pending language review and parity gates.
use std::collections::BTreeSet;
use crate::ast::{Expr, ExprKind};
use crate::skinning::{Deformation, JointInfluence, SkeletalBinding, WeightField};

fn num(e: &Expr) -> Result<f64, String> {
    let v = match &e.kind {
        ExprKind::Num(s) => s.parse::<f64>().map_err(|_| format!("deform: expected finite numeric literal, got {s:?}"))?,
        ExprKind::Unary(op, value) if op == "-" || op == "neg" => -num(value)?,
        _ => return Err("deform: expected a numeric literal (parameter-dependent fields are not supported yet)".into()),
    };
    if !v.is_finite() {
        return Err("deform: all numeric field parameters must be finite".into());
    }
    Ok(v)
}

fn call<'a>(e: &'a Expr, expected: &str) -> Result<(&'a [Expr], &'a [(String, Expr)]), String> {
    let ExprKind::Call { head, pos, named } = &e.kind else {
        return Err(format!("deform: expected {expected}(...)"));
    };
    if !matches!(&head.kind, ExprKind::Name(s) if s == expected) {
        return Err(format!("deform: expected {expected}(...)"));
    }
    Ok((pos, named))
}

fn arg<'a>(named: &'a [(String, Expr)], key: &str) -> Result<&'a Expr, String> {
    let mut matches = named.iter().filter(|(k, _)| k == key).map(|(_, v)| v);
    let first = matches.next().ok_or_else(|| format!("deform: missing {key}: argument"))?;
    if matches.next().is_some() {
        return Err(format!("deform: duplicate {key}: argument"));
    }
    Ok(first)
}

fn field(e: &Expr) -> Result<WeightField, String> {
    match &e.kind {
        ExprKind::Num(_) | ExprKind::Unary(_, _) => Ok(WeightField::Constant { value: num(e)? }),
        ExprKind::Bin(op, a, b) if op == "*" => Ok(WeightField::Product {
            factors: vec![field(a)?, field(b)?],
        }),
        ExprKind::Bin(op, a, b) if op == "+" => Ok(WeightField::Sum {
            terms: vec![field(a)?, field(b)?],
        }),
        ExprKind::Bin(op, a, b) if op == "-" && num(a).ok() == Some(1.0) =>
            Ok(WeightField::Complement { of: Box::new(field(b)?) }),
        ExprKind::Call { head, .. } if matches!(&head.kind, ExprKind::Name(s) if s == "complement") => {
            let (pos, named) = call(e, "complement")?;
            if pos.len() != 1 || !named.is_empty() {
                return Err("deform: complement expects one field".into());
            }
            Ok(WeightField::Complement { of: Box::new(field(&pos[0])?) })
        }
        ExprKind::Call { head, .. } if matches!(&head.kind, ExprKind::Name(s) if s == "smoothstep") => {
            let (pos, named) = call(e, "smoothstep")?;
            if pos.len() != 1 || !named.is_empty() {
                return Err("deform: smoothstep expects one mask".into());
            }
            Ok(WeightField::Smoothstep { of: Box::new(field(&pos[0])?) })
        }
        ExprKind::Call { head, .. } if matches!(&head.kind, ExprKind::Name(s) if s == "ramp") => {
            let (pos, named) = call(e, "ramp")?;
            if !pos.is_empty() || named.len() != 2 ||
                named.iter().any(|(k, _)| k != "along" && k != "over") {
                return Err("deform: ramp expects along:(x,y,z), over:start..end".into());
            }
            let axis = match &arg(named, "along")?.kind {
                ExprKind::Vec(v) if v.len() == 3 => [num(&v[0])?, num(&v[1])?, num(&v[2])?],
                _ => return Err("deform: ramp along: requires a 3-vector".into()),
            };
            let ExprKind::Range(start, end) = &arg(named, "over")?.kind else {
                return Err("deform: ramp over: requires start..end".into());
            };
            let start = num(start)?;
            let end = num(end)?;
            if end <= start || axis.iter().all(|a| *a == 0.0) {
                return Err("deform: ramp needs increasing bounds and a nonzero axis".into());
            }
            Ok(WeightField::Ramp { axis, start, end })
        }
        _ => Err("deform: expected finite weight, ramp(...), complement(...), or +/* field expression".into()),
    }
}

/// Lower the source binding against the actually compiled joint palette.
/// Refuses unknown and duplicate identities; never picks a joint by suffix.
pub fn lower_binding(expr: &Expr, joints: &[String]) -> Result<Deformation, String> {
    let (pos, named) = call(expr, "weights")?;
    if !pos.is_empty() || named.is_empty() {
        return Err("deform: weights expects one or more named joint fields".into());
    }
    // A duplicated resolved palette identity makes binding ambiguous even if
    // the authored weights mention it only once. Fail before lowering fields.
    let palette: BTreeSet<_> = joints.iter().map(String::as_str).collect();
    if palette.len() != joints.len() {
        return Err("deform: duplicate resolved joint identity in palette".into());
    }
    let mut seen = BTreeSet::new();
    let mut influences = Vec::new();
    for (joint, value) in named {
        if !seen.insert(joint.as_str()) {
            return Err(format!("deform: duplicate influence {joint:?}"));
        }
        if !joints.iter().any(|j| j == joint) {
            return Err(format!("deform: unknown joint {joint:?}"));
        }
        influences.push(JointInfluence { joint: joint.clone(), field: field(value)? });
    }
    Ok(Deformation {
        skin: SkeletalBinding { influences },
        correctives: Vec::new(),
    })
}


/// Shared field-to-rest-displacement lowering seam (I0/I1).
///
/// This is an internal expression adapter, not ratified source grammar. The
/// vector is expressed in the part's completed-rest coordinate frame and the
/// dimensionless mask uses exactly the same analytic algebra as `deform`.
/// Sampling into vertices belongs only in the GLB realizer.
pub fn lower_displacement_field(expr: &Expr) -> Result<crate::skinning::DisplacementField, String> {
    let (pos, named) = call(expr, "displacement")?;
    if !pos.is_empty() || named.len() != 2 ||
        named.iter().any(|(key, _)| key != "vector" && key != "mask") {
        return Err("displace: expected displacement(vector:(x,y,z), mask:field)".into());
    }
    let vector = match &arg(named, "vector")?.kind {
        ExprKind::Vec(values) if values.len() == 3 =>
            [num(&values[0])?, num(&values[1])?, num(&values[2])?],
        _ => return Err("displace: vector must be a finite 3-vector in rest coordinates".into()),
    };
    // Resolve both required keys before field evaluation: a duplicated vector
    // or mask must not silently select the first source expression.
    let mask = field(arg(named, "mask")?)?;
    // Validate even constant expressions before they reach geometry lowering.
    // Spatial fields are subsequently checked at each evaluation address.
    mask.evaluate([0.0, 0.0, 0.0])?;
    Ok(crate::skinning::DisplacementField { vector, mask })
}


/// Lower an internal pose-activated corrective against resolved joint identities.
///
/// This is an experimental compiler seam, not accepted surface grammar.
/// The response reads the physical joint coordinate, never clip time or the
/// declared DOF bounds. Its interval is authored independently of animation.
pub fn lower_corrective(
    name: &str,
    displacement: &Expr,
    response: &Expr,
    joints: &[String],
    rest_pose: &std::collections::BTreeMap<String, f64>,
) -> Result<crate::skinning::CorrectiveTarget, String> {
    use crate::skinning::{CorrectiveTarget, PoseDriver, PoseFactor};
    if name.is_empty() {
        return Err("correct: target name must not be empty".into());
    }
    let palette: BTreeSet<_> = joints.iter().map(String::as_str).collect();
    if palette.len() != joints.len() {
        return Err("correct: duplicate resolved joint identity in palette".into());
    }
    fn factors(expr: &Expr, joints: &[String], out: &mut Vec<PoseFactor>) -> Result<(), String> {
        if let ExprKind::Bin(op, left, right) = &expr.kind {
            if op == "*" {
                factors(left, joints, out)?;
                factors(right, joints, out)?;
                return Ok(());
            }
        }
        let (pos, named) = call(expr, "activate")?;
        if pos.len() != 1 || named.len() != 1 || named[0].0 != "over" {
            return Err("correct: activate requires one joint and over:start..end".into());
        }
        let joint = match &pos[0].kind {
            ExprKind::Name(joint) => joint,
            _ => return Err("correct: activate joint must be a resolved joint name".into()),
        };
        if !joints.iter().any(|known| known == joint) {
            return Err(format!("correct: unknown joint {joint:?}"));
        }
        if out.iter().any(|factor| factor.joint == *joint) {
            return Err(format!("correct: duplicate pose factor for {joint:?}"));
        }
        let ExprKind::Range(start, end) = &named[0].1.kind else {
            return Err("correct: activate over: requires start..end".into());
        };
        let (start, end) = (num(start)?, num(end)?);
        if start == end {
            return Err("correct: activate interval must have nonzero width".into());
        }
        out.push(PoseFactor { joint: joint.clone(), start, end });
        Ok(())
    }
    let mut terms = Vec::new();
    factors(response, joints, &mut terms)?;
    let target = CorrectiveTarget {
        name: name.to_owned(),
        displacement: lower_displacement_field(displacement)?,
        driver: PoseDriver { factors: terms },
    };
    // Reject corrections active at the resolved bind pose, not just at q=0.
    let activation = target.driver.evaluate(rest_pose)?;
    if activation.abs() > 1e-9 {
        return Err(format!("correct: {name:?} activates at the resolved rest pose"));
    }
    Ok(target)
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::parser::parse_expr;
    use std::collections::BTreeMap;

    fn expression(source: &str) -> Expr {
        parse_expr(source).expect("valid experimental expression")
    }

    #[test]
    fn authored_adapters_reject_ambiguous_resolved_joint_palettes() {
        let joints = vec!["instance/elbow".to_owned(), "instance/elbow".to_owned()];
        let binding = expression("weights(instance:1)");
        assert!(lower_binding(&binding, &joints).unwrap_err().contains("duplicate resolved joint"));
        let displacement = expression("displacement(vector:(0,0.1,0), mask:1)");
        let response = expression("activate(elbow, over:0..2)");
        let rest = BTreeMap::new();
        assert!(lower_corrective("bulge", &displacement, &response, &joints, &rest)
            .unwrap_err().contains("duplicate resolved joint"));
    }

    #[test]
    fn authored_displacement_samples_stable_rest_domain_at_two_resolutions() {
        let field = lower_displacement_field(&expression(
            "displacement(vector:(0,0,0.2), mask:ramp(along:(0,0,1), over:0..1))"
        )).expect("lower displacement");
        for divisions in [8, 64] {
            for i in 0..=divisions {
                let z = i as f64 / divisions as f64;
                let point = [0.0, 0.0, z];
                let completed = field.apply_rest(point).expect("completed rest");
                assert!((completed[2] - (z + 0.2 * z)).abs() < 1e-12);
                assert_eq!(completed[0], 0.0);
            }
        }
    }

    #[test]
    fn authored_sculpt_and_corrective_share_rest_mask_across_sampling_densities() {
        // Exercise the actual authored expression adapters together: permanent
        // displacement changes completed rest geometry, but neither the skin
        // influence nor the corrective may resample its moved coordinate.
        let sculpt = lower_displacement_field(&expression(
            "displacement(vector:(0.25,0,0), mask:ramp(along:(1,0,0), over:0..1))"
        )).expect("authored rest sculpt");
        let binding = lower_binding(&expression(
            "weights(upper:complement(ramp(along:(1,0,0), over:0..1)), elbow:ramp(along:(1,0,0), over:0..1))"
        ), &["upper".into(), "elbow".into()]).expect("authored skin binding");
        let rest = BTreeMap::from([("elbow".to_owned(), 0.0)]);
        let correction = lower_corrective(
            "crease",
            &expression("displacement(vector:(0,0.2,0), mask:ramp(along:(1,0,0), over:0..1))"),
            &expression("activate(elbow, over:0..2)"),
            &["elbow".into()],
            &rest,
        ).expect("authored corrective");
        let deformation = Deformation {
            skin: binding.skin,
            correctives: vec![correction],
        };
        let pose = BTreeMap::from([("elbow".to_owned(), 1.0)]);
        for divisions in [8, 64] {
            for i in 0..=divisions {
                let x = i as f64 / divisions as f64;
                let address = [x, 0.0, 0.0];
                let completed = sculpt.apply_rest(address).expect("completed rest");
                let corrected = deformation.corrected_point_at(completed, address, &pose)
                    .expect("corrected completed rest");
                assert!((completed[0] - (x + 0.25 * x)).abs() < 1e-12);
                assert!((corrected[1] - 0.1 * x).abs() < 1e-12);
                assert!((corrected[0] - completed[0]).abs() < 1e-12);
                let elbow = deformation.skin.influences.iter()
                    .find(|influence| influence.joint == "elbow").unwrap();
                assert!((elbow.field.evaluate(address).unwrap() - x).abs() < 1e-12);
                // This intentionally differs from sampling at completed rest:
                // the original chart address is retained across all consumers.
                if i > 0 && i < divisions {
                    let shifted = elbow.field.evaluate(completed).unwrap();
                    assert!(shifted > x);
                }
            }
        }
    }

    #[test]
    fn authored_displacement_rejects_duplicate_named_arguments() {
        for source in [
            "displacement(vector:(0,0,1), vector:(0,0,2), mask:1)",
            "displacement(vector:(0,0,1), mask:1, mask:0)",
        ] {
            let error = lower_displacement_field(&expression(source))
                .expect_err("ambiguous authored field must fail closed");
            assert!(error.contains("duplicate"), "{source}: {error}");
        }
    }

    #[test]
    fn authored_corrective_rejects_duplicate_joint_factors_and_non_neutral_rest() {
        let displacement = expression("displacement(vector:(0,0.1,0), mask:1)");
        let joints = vec!["elbow".to_string()];
        let rest = BTreeMap::from([("elbow".to_string(), 0.0)]);
        let duplicate = expression("activate(elbow, over:0..2) * activate(elbow, over:0..3)");
        assert!(lower_corrective("bulge", &displacement, &duplicate, &joints, &rest)
            .unwrap_err().contains("duplicate pose factor"));
        let zero_width = expression("activate(elbow, over:1..1)");
        assert!(lower_corrective("bulge", &displacement, &zero_width, &joints, &rest)
            .unwrap_err().contains("nonzero width"));
        let active_at_rest = expression("activate(elbow, over:-1..1)");
        assert!(lower_corrective("bulge", &displacement, &active_at_rest, &joints, &rest)
            .unwrap_err().contains("rest pose"));
    }

    #[test]
    fn authored_corrective_depends_on_resolved_pose_not_clip_time() {
        let displacement = expression("displacement(vector:(0,0.1,0), mask:1)");
        let response = expression("activate(elbow, over:0..2)");
        let joints = vec!["elbow".to_string()];
        let rest = BTreeMap::from([("elbow".to_string(), 0.0)]);
        let target = lower_corrective("elbow_bulge", &displacement, &response, &joints, &rest)
            .expect("lower pose correction");
        let q = BTreeMap::from([("elbow".to_string(), 1.0)]);
        assert!((target.driver.evaluate(&q).unwrap() - 0.5).abs() < 1e-12);
        assert_eq!(target.driver.evaluate(&rest).unwrap(), 0.0);
        let active_rest = BTreeMap::from([("elbow".to_string(), 1.0)]);
        assert!(lower_corrective("elbow_bulge", &displacement, &response, &joints, &active_rest)
            .unwrap_err().contains("rest pose"));
        assert!(lower_corrective("elbow_bulge", &displacement, &response,
            &["different_joint".to_string()], &rest).unwrap_err().contains("unknown joint"));
    }
}
