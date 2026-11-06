//! Resolution-independent *internal* skeletal binding evaluator (Phase 1).
//!
//! This module does not introduce new source syntax or a wire schema. It defines
//! the numeric meaning of explicit influence fields so an eventual compiler,
//! authoring tool and GLB realizer can agree on it before a grammar is ratified.
//! A field is evaluated at a REST-space position, not at a tessellated index.
//!
//! See agent-plans/2026-11-02-skeletal-deformation-integration.md.

use std::collections::BTreeSet;

use crate::mat4::{Mat4, Vec3};

/// A scalar influence field on the part's REST-geometry coordinate domain.
///
/// The algebra is deliberately small and **not a ratified Aitna grammar**.
/// `Ramp` measures signed distance projected along a unit axis: it is zero
/// at/below `start`, one at/above `end`, and linear in between.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WeightField {
    Constant { value: f64 },
    Ramp { axis: Vec3, start: f64, end: f64 },
    Complement { of: Box<WeightField> },
    /// C1 dimensionless mask shared by skin influences and displacement.
    Smoothstep { of: Box<WeightField> },
    Product { factors: Vec<WeightField> },
    Sum { terms: Vec<WeightField> },
}

/// One named joint and its explicit scalar field.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct JointInfluence {
    pub joint: String,
    pub field: WeightField,
}

/// A rest-space binding to *existing* articulated joint identifiers.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SkeletalBinding {
    pub influences: Vec<JointInfluence>,
}

/// An authored displacement field on the **same** rest domain as skin
/// influences. Evaluation returns a vector, without choosing a mesh density.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DisplacementField {
    pub vector: Vec3,
    pub mask: WeightField,
}

/// A scalar pose interval on an *existing* joint's articulated DOF.
/// Forward and reverse intervals both work; `start == end` does not.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PoseFactor {
    pub joint: String,
    pub start: f64,
    pub end: f64,
}

/// A corrective's activation is the product of its factor ramps. This gives
/// deterministic, continuous activation for a flexion+twist combination and
/// requires no additional anatomy-specific degrees of freedom.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PoseDriver {
    pub factors: Vec<PoseFactor>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CorrectiveTarget {
    pub name: String,
    pub displacement: DisplacementField,
    pub driver: PoseDriver,
}

/// Binding plus optional corrective morphs; designed to live on an existing
/// part. This is currently an **internal/wire prototype**, not approved syntax.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Deformation {
    pub skin: SkeletalBinding,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub correctives: Vec<CorrectiveTarget>,
}

/// Evaluate a set of authored rest sculpt fields at one stable chart address.
/// All fields see the *original* address, never another field's output. This
/// avoids source-order dependence and keeps material/skin masks registered.
/// Mesh vertices may sample this function at export time, but are not its domain.
pub fn complete_rest_fields(original: Vec3, fields: &[DisplacementField]) -> Result<Vec3, String> {
    if !finite_vec3(original) {
        return Err("displace: non-finite original rest point".into());
    }
    // Sorting numeric contributions makes the reduction independent of authored
    // declaration order even when several sculpt layers overlap.
    let mut deltas = Vec::with_capacity(fields.len());
    for field in fields {
        deltas.push(field.evaluate(original)?);
    }
    deltas.sort_unstable_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then(a[1].total_cmp(&b[1]))
            .then(a[2].total_cmp(&b[2]))
    });
    let mut sum = [0.0_f64; 3];
    let mut error = [0.0_f64; 3];
    for delta in deltas {
        for i in 0..3 {
            let next = sum[i] + delta[i];
            if sum[i].abs() >= delta[i].abs() {
                error[i] += (sum[i] - next) + delta[i];
            } else {
                error[i] += (delta[i] - next) + sum[i];
            }
            sum[i] = next;
        }
    }
    let completed = std::array::from_fn(|i| original[i] + (sum[i] + error[i]));
    if !finite_vec3(completed) {
        return Err("displace: completed rest point is non-finite".into());
    }
    Ok(completed)
}

impl DisplacementField {
    /// Complete a rest-space point before seats, joint bind frames, and skinning.
    /// The caller retains the original chart address for masks/materials; this
    /// method never uses a mesh index or reparameterizes the surface.
    pub fn apply_rest(&self, original_rest_point: Vec3) -> Result<Vec3, String> {
        complete_rest_fields(original_rest_point, std::slice::from_ref(self))
    }

    pub fn evaluate(&self, point: Vec3) -> Result<Vec3, String> {
        if !finite_vec3(self.vector) {
            return Err("corrective: non-finite displacement vector".into());
        }
        let w = self.mask.evaluate(point)?;
        let v = self.vector.map(|c| c * w);
        if !finite_vec3(v) {
            return Err("corrective: displacement is not finite".into());
        }
        Ok(v)
    }
}

/// Explicit behavior outside an authored physical response interval.
/// This is a boundary policy, not a new easing family. The same named/custom
/// Aitna Ease shapes the response inside the interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoseExtrapolation {
    /// Hold the Ease's endpoint value outside the authored interval.
    Hold,
    /// Extend the authored Ease's function outside the interval. Some Ease
    /// constructors internally clamp; that behavior remains their own law.
    Extend,
    /// Reject a pose outside the response's physical interval.
    Error,
}

impl PoseDriver {
    pub fn evaluate(&self, pose: &std::collections::BTreeMap<String, f64>) -> Result<f64, String> {
        // The existing experimental activate(...) syntax denotes linear ease.
        // A source-authored typed Ease can use the same evaluator without a
        // second response-specific interpolation implementation.
        let linear = crate::easing::family("linear", "inOut")
            .expect("linear is a built-in Ease family");
        self.evaluate_with_ease(pose, &linear)
    }

    /// Evaluate physical joint coordinates through Aitna's existing Ease
    /// algebra, not animation time or a joint's declared bounds. Outside the
    /// authored physical interval, the normalized input is held at 0 or 1;
    /// the Ease controls interpolation and its own output shape.
    pub fn evaluate_with_ease(
        &self,
        pose: &std::collections::BTreeMap<String, f64>,
        ease: &crate::easing::Ease,
    ) -> Result<f64, String> {
        self.evaluate_with_ease_and_extrapolation(pose, ease, PoseExtrapolation::Hold)
    }

    /// Evaluate resolved physical coordinates with explicit outside-interval
    /// behavior, reusing the same typed Ease as the animation algebra.
    pub fn evaluate_with_ease_and_extrapolation(
        &self,
        pose: &std::collections::BTreeMap<String, f64>,
        ease: &crate::easing::Ease,
        extrapolation: PoseExtrapolation,
    ) -> Result<f64, String> {
        if self.factors.is_empty() {
            return Err("corrective: pose driver needs at least one factor".into());
        }
        // A response is a product of physical-DOF factors, not an ordered
        // sequence of authored operations. Sort the evaluated factors before
        // multiplication so reordering factors cannot alter f64 rounding.
        let mut activations = Vec::with_capacity(self.factors.len());
        for f in &self.factors {
            let q = *pose
                .get(&f.joint)
                .ok_or_else(|| format!("corrective: unknown pose joint '{}'", f.joint))?;
            let span = f.end - f.start;
            if !q.is_finite()
                || !f.start.is_finite()
                || !f.end.is_finite()
                || !span.is_finite()
                || span.abs() < 1e-12
            {
                return Err(format!(
                    "corrective: invalid pose interval for '{}'",
                    f.joint
                ));
            }
            // Compare in physical joint coordinates before subtracting. An
            // extreme but finite pose may be outside the response interval;
            // subtracting first can overflow to infinity and conceal a
            // malformed response. Outside behaviour is explicitly saturated.
            let before = if span > 0.0 { q < f.start } else { q > f.start };
            let after = if span > 0.0 { q > f.end } else { q < f.end };
            if (before || after) && extrapolation == PoseExtrapolation::Error {
                return Err(format!(
                    "corrective: physical pose outside response interval for '{}'", f.joint
                ));
            }
            // For interior values this is exactly (q-start)/(end-start).
            // Avoid subtracting when outside the interval under Hold, since
            // extreme finite coordinates can overflow an otherwise valid span.
            let normalized = if extrapolation == PoseExtrapolation::Hold && before {
                0.0
            } else if extrapolation == PoseExtrapolation::Hold && after {
                1.0
            } else {
                (q - f.start) / span
            };
            if !normalized.is_finite() {
                return Err(format!(
                    "corrective: non-finite normalized physical response for '{}'", f.joint
                ));
            }
            let activation = ease(normalized);
            if !activation.is_finite() {
                return Err(format!(
                    "corrective: undefined eased activation for '{}'",
                    f.joint
                ));
            }
            activations.push(activation);
        }
        activations.sort_unstable_by(f64::total_cmp);
        let mut weight = 1.0;
        for activation in activations {
            weight *= activation;
            if !weight.is_finite() {
                return Err("corrective: pose response product is non-finite".into());
            }
        }
        Ok(weight)
    }
}

impl Deformation {
    /// Correct rest-space position first; the caller then skins it using
    /// `evaluate_lbs`. Multiple correctives compose additively.
    pub fn corrected_point(
        &self,
        point: Vec3,
        pose: &std::collections::BTreeMap<String, f64>,
    ) -> Result<Vec3, String> {
        self.corrected_point_at(point, point, pose)
    }

    /// Apply pose corrections to completed-rest geometry, evaluating every
    /// spatial field at the original stable rest-domain address. Sculpting
    /// must not move the address used by masks, materials, or skin influences.
    /// The completed-rest point is the additive origin; all targets sample
    /// the same address, independently of their declaration order.
    pub fn corrected_point_at(
        &self,
        completed_rest: Vec3,
        stable_rest_address: Vec3,
        pose: &std::collections::BTreeMap<String, f64>,
    ) -> Result<Vec3, String> {
        if !finite_vec3(completed_rest) || !finite_vec3(stable_rest_address) {
            return Err("corrective: non-finite rest geometry or chart address".into());
        }
        // Evaluate every target against the same completed-rest chart address.
        // Canonicalize by the actual vector contribution, not the user-visible
        // target name: renaming or reordering corrective layers cannot change
        // the denotation through floating-point reduction order.
        let mut deltas = Vec::with_capacity(self.correctives.len());
        for target in &self.correctives {
            let activation = target.driver.evaluate(pose)?;
            let displacement = target.displacement.evaluate(stable_rest_address)?;
            let delta = displacement.map(|component| activation * component);
            if !finite_vec3(delta) {
                return Err("corrective: non-finite contribution".into());
            }
            deltas.push(delta);
        }
        deltas.sort_unstable_by(|a, b| {
            a[0].total_cmp(&b[0])
                .then(a[1].total_cmp(&b[1]))
                .then(a[2].total_cmp(&b[2]))
        });
        let mut sum = [0.0f64; 3];
        let mut compensation = [0.0f64; 3];
        for delta in deltas {
            for i in 0..3 {
                let contribution = delta[i];
                let next = sum[i] + contribution;
                if sum[i].abs() >= contribution.abs() {
                    compensation[i] += (sum[i] - next) + contribution;
                } else {
                    compensation[i] += (contribution - next) + sum[i];
                }
                sum[i] = next;
            }
        }
        let out = std::array::from_fn(|i| completed_rest[i] + (sum[i] + compensation[i]));
        if !finite_vec3(out) {
            return Err("corrective: non-finite corrected point".into());
        }
        Ok(out)
    }

    /// Evaluate a source-authored part at an arbitrary resolved rig pose.
    ///
    /// This is the engine-level path, independent of animation time and GLB's
    /// four-influence/f32 representation. Spatial masks are always evaluated
    /// at the stable original rest-domain address; permanent sculpt fields
    /// complete the rest embedding before pose correctives and skinning.
    pub fn evaluate_pose_at(
        &self,
        rest_address: Vec3,
        rest_sculpt: &[DisplacementField],
        pose: &std::collections::BTreeMap<String, f64>,
        joint_ids: &[String],
        posed_world: &[Mat4],
        inverse_bind: &[Mat4],
    ) -> Result<Vec3, String> {
        if joint_ids.len() != posed_world.len() || joint_ids.len() != inverse_bind.len() {
            return Err("deformation: joint palette and transform counts disagree".into());
        }
        let completed_rest = complete_rest_fields(rest_address, rest_sculpt)?;
        self.evaluate_completed_pose_at(completed_rest, rest_address, pose, joint_ids, posed_world, inverse_bind)
    }

    /// Lower a mesh that has already realized its permanent rest sculpt.
    /// Exporters pass the completed mesh position and its separate stable
    /// original chart address, preventing either double-sculpting or mask drift.
    pub fn evaluate_completed_pose_at(
        &self,
        completed_rest: Vec3,
        rest_address: Vec3,
        pose: &std::collections::BTreeMap<String, f64>,
        joint_ids: &[String],
        posed_world: &[Mat4],
        inverse_bind: &[Mat4],
    ) -> Result<Vec3, String> {
        if joint_ids.len() != posed_world.len() || joint_ids.len() != inverse_bind.len() {
            return Err("deformation: joint palette and transform counts disagree".into());
        }
        let corrected_rest = self.corrected_point_at(completed_rest, rest_address, pose)?;
        let influences = self.skin.weights(rest_address, joint_ids)?;
        evaluate_lbs_full(corrected_rest, &influences, posed_world, inverse_bind)
    }

    pub fn check_neutral(
        &self,
        rest_pose: &std::collections::BTreeMap<String, f64>,
    ) -> Result<(), String> {
        let mut names = BTreeSet::new();
        for t in &self.correctives {
            if t.name.is_empty() || !names.insert(t.name.as_str()) {
                return Err(format!(
                    "corrective: empty or duplicate target '{}'",
                    t.name
                ));
            }
            let weight = t.driver.evaluate(rest_pose)?;
            if weight.abs() > 1e-9 {
                return Err(format!(
                    "corrective: '{}' activates at rest (weight {weight}); \
                     rest-space targets must be neutral at bind pose",
                    t.name
                ));
            }
        }
        Ok(())
    }
}

/// One glTF-compatible four-slot sample. Slots are indices into the caller's
/// ordered joint table; unused slots have zero weight. The abstract value is
/// `SkeletalBinding`, not this sampled representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinSample {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

fn finite_vec3(p: Vec3) -> bool {
    p.iter().all(|n| n.is_finite())
}

impl WeightField {
    /// Evaluate the *un-normalized* nonnegative field at a rest-space point.
    /// Validation is strict: an invalid field is not clamped or silently
    /// converted to zero. Only the explicit ramp law clamps to [0, 1].
    pub fn evaluate(&self, p: Vec3) -> Result<f64, String> {
        if !finite_vec3(p) {
            return Err("skinning: non-finite rest-space point".into());
        }
        let value = match self {
            Self::Constant { value } => *value,
            Self::Ramp { axis, start, end } => {
                if !finite_vec3(*axis) || !start.is_finite() || !end.is_finite() {
                    return Err("skinning: ramp contains a non-finite parameter".into());
                }
                if end <= start {
                    return Err("skinning: ramp end must exceed start".into());
                }
                let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
                if !len.is_finite() || len <= 1e-12 {
                    return Err("skinning: ramp axis is degenerate".into());
                }
                let span = end - start;
                let along = (axis[0] * p[0] + axis[1] * p[1] + axis[2] * p[2]) / len;
                if !span.is_finite() || !along.is_finite() {
                    return Err("skinning: ramp projection or extent overflows".into());
                }
                ((along - start) / span).clamp(0.0, 1.0)
            }
            Self::Complement { of } => 1.0 - of.evaluate(p)?,
            Self::Smoothstep { of } => {
                let t = of.evaluate(p)?;
                if t > 1.0 {
                    return Err("skinning: smoothstep requires a unit-interval mask".into());
                }
                t * t * (3.0 - 2.0 * t)
            },
            Self::Product { factors } => {
                if factors.is_empty() {
                    return Err("skinning: empty field product".into());
                }
                // Field algebra is commutative: source declaration order must
                // not determine rounding or exported skin weights.
                let mut values = factors.iter().map(|f| f.evaluate(p))
                    .collect::<Result<Vec<_>, _>>()?;
                values.sort_unstable_by(f64::total_cmp);
                let mut result = 1.0;
                for value in values {
                    result *= value;
                }
                result
            }
            Self::Sum { terms } => {
                if terms.is_empty() {
                    return Err("skinning: empty field sum".into());
                }
                let mut values = terms.iter().map(|f| f.evaluate(p))
                    .collect::<Result<Vec<_>, _>>()?;
                values.sort_unstable_by(f64::total_cmp);
                // Neumaier compensated reduction avoids losing small masks
                // when large and small fields share a rest-domain sample.
                let mut sum = 0.0_f64;
                let mut correction = 0.0_f64;
                for value in values {
                    let next = sum + value;
                    if sum.abs() >= value.abs() {
                        correction += (sum - next) + value;
                    } else {
                        correction += (value - next) + sum;
                    }
                    sum = next;
                }
                sum + correction
            }
        };
        if !value.is_finite() || value < 0.0 {
            return Err(format!(
                "skinning: influence is non-finite or negative ({value}); no implicit clipping"
            ));
        }
        Ok(value)
    }
}

impl SkeletalBinding {
    /// The full, engine-independent value at a rest point. This retains every
    /// active joint and f64 weight. A consumer that supports more than four
    /// joint influences can lower this without changing Aitna's semantics.
    pub fn weights(&self, p: Vec3, joint_ids: &[String]) -> Result<Vec<(usize, f64)>, String> {
        if self.influences.is_empty() {
            return Err("skinning: a binding has no influences".into());
        }
        // A duplicated palette ID is ambiguous even if a particular binding
        // only names it once. Selecting the first match would silently route
        // an instanced part to another instance's joint.
        let mut palette_ids = BTreeSet::new();
        for id in joint_ids {
            if !palette_ids.insert(id.as_str()) {
                return Err(format!("skinning: duplicate joint identity '{id}' in palette"));
            }
        }
        let mut seen = BTreeSet::new();
        let mut entries = Vec::new();
        let mut total = 0.0f64;
        for inf in &self.influences {
            if !seen.insert(inf.joint.as_str()) {
                return Err(format!(
                    "skinning: duplicate joint influence '{}'",
                    inf.joint
                ));
            }
            let idx = joint_ids
                .iter()
                .position(|s| s == &inf.joint)
                .ok_or_else(|| format!("skinning: unknown joint '{}'", inf.joint))?;
            let w = inf.field.evaluate(p)?;
            if w > 0.0 {
                entries.push((idx, w));
                total += w;
            }
        }
        if !total.is_finite() || total <= 0.0 {
            return Err("skinning: no positive influence covers rest-space point".into());
        }
        Ok(entries.into_iter().map(|(j, w)| (j, w / total)).collect())
    }

    /// Lower the full weight value into glTF v1's four-joint palette. The
    /// count limit and u16 joint indices are **export constraints**, never
    /// properties of the authored binding.
    pub fn sample(&self, p: Vec3, joint_ids: &[String]) -> Result<SkinSample, String> {
        let entries = self.weights(p, joint_ids)?;
        if entries.len() > 4 {
            return Err(format!(
                "skinning: {} active joints exceed four-influence GLB limit",
                entries.len()
            ));
        }
        let mut sample = SkinSample {
            joints: [0; 4],
            weights: [0.0; 4],
        };
        for (i, (idx, weight)) in entries.into_iter().enumerate() {
            sample.joints[i] = u16::try_from(idx)
                .map_err(|_| "skinning: joint table exceeds u16 glTF indices".to_owned())?;
            // The authored f64 field may contain a contribution too small for
            // glTF's f32 weight accessor. Never silently drop an active joint:
            // that changes the deformation and hides a consumer limitation.
            let lowered = weight as f32;
            if lowered == 0.0 && weight > 0.0 {
                return Err(format!(
                    "skinning: active joint '{}' weight underflows glTF f32",
                    joint_ids[idx]
                ));
            }
            sample.weights[i] = lowered;
        }
        // f32 rounding may move the sum a few ulps from one. Correct the
        // strongest weight without changing the represented joint set.
        let sum: f32 = sample.weights.iter().sum();
        let strongest = sample
            .weights
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(i, _)| i)
            .expect("four slots");
        sample.weights[strongest] += 1.0 - sum;
        Ok(sample)
    }

    /// Sample arbitrary resolution. Each call evaluates the same field value
    /// at the same rest point: the caller chooses the tessellation.
    pub fn sample_points(
        &self,
        points: &[Vec3],
        joint_ids: &[String],
    ) -> Result<Vec<SkinSample>, String> {
        points.iter().map(|p| self.sample(*p, joint_ids)).collect()
    }
}

/// Checked inverse bind matrices in the SAME local/world frame as the input
/// geometry. Fails closed rather than invoking Mat4::inverse on singular rigs.
pub fn inverse_binds(rest_world: &[Mat4]) -> Result<Vec<Mat4>, String> {
    rest_world
        .iter()
        .enumerate()
        .map(|(i, m)| {
            if !m.m.iter().all(|x| x.is_finite())
                || !m.linear_det().is_finite()
                || m.linear_det().abs() < 1e-12
            {
                return Err(format!(
                    "skinning: non-invertible rest transform for joint {i}"
                ));
            }
            Ok(m.inverse())
        })
        .collect()
}

/// Replicate source-vertex samples in the exact per-triangle corner order
/// the textured GLB material writer emits. This is an exporter adaptation,
/// not a new semantic domain or an interpolation of weights.
pub fn samples_for_corners(
    source_samples: &[SkinSample],
    triangles: &[[u32; 3]],
    triangle_order: &[usize],
) -> Result<Vec<SkinSample>, String> {
    let mut out = Vec::with_capacity(triangle_order.len() * 3);
    for &ti in triangle_order {
        let tri = triangles
            .get(ti)
            .ok_or_else(|| format!("skinning: triangle index {ti} is missing"))?;
        for &vi in tri {
            out.push(
                *source_samples
                    .get(vi as usize)
                    .ok_or_else(|| format!("skinning: vertex index {vi} is missing"))?,
            );
        }
    }
    Ok(out)
}

/// World matrices of the **actual exported rest-node hierarchy**.
/// Uses the established animation baker's special exact travel rest frames;
/// `rigmath::joint_worlds` is not equivalent for travel nodes at rest.
pub fn rest_joint_worlds(joints: &[crate::rigmath::Joint]) -> Result<Vec<Mat4>, String> {
    use std::collections::HashMap;

    // Validate identities before calling the animation baker: it indexes rest
    // transforms by joint name, so duplicates would already have been collapsed.
    let mut by_id = HashMap::with_capacity(joints.len());
    for (i, joint) in joints.iter().enumerate() {
        if by_id.insert(joint.id.as_str(), i).is_some() {
            return Err(format!(
                "skinning: duplicate joint identity '{}' in rig",
                joint.id
            ));
        }
    }
    let locals = crate::anim::rest_node_transforms(joints);
    let mut out: Vec<Option<Mat4>> = vec![None; joints.len()];
    let mut visiting = vec![false; joints.len()];

    fn resolve(
        i: usize,
        joints: &[crate::rigmath::Joint],
        locals: &std::collections::BTreeMap<String, (Vec3, crate::rigmath::Quat)>,
        by_id: &HashMap<&str, usize>,
        out: &mut [Option<Mat4>],
        visiting: &mut [bool],
    ) -> Result<Mat4, String> {
        if let Some(w) = &out[i] {
            return Ok(w.clone());
        }
        if visiting[i] {
            return Err(format!(
                "skinning: joint cycle involving '{}'",
                joints[i].id
            ));
        }
        visiting[i] = true;
        let (t, q) = locals
            .get(&joints[i].id)
            .ok_or_else(|| format!("skinning: missing rest transform '{}'", joints[i].id))?;
        let local = Mat4::translate(*t).matmul(&crate::rigmath::quat_to_mat4(*q));
        let world = match joints[i].parent.as_deref() {
            Some(p) => {
                let &parent = by_id.get(p).ok_or_else(|| {
                    format!(
                        "skinning: unknown parent joint '{}' of '{}'",
                        p, joints[i].id
                    )
                })?;
                resolve(parent, joints, locals, by_id, out, visiting)?.matmul(&local)
            }
            None => local,
        };
        visiting[i] = false;
        out[i] = Some(world.clone());
        Ok(world)
    }

    for i in 0..joints.len() {
        resolve(i, joints, &locals, &by_id, &mut out, &mut visiting)?;
    }
    Ok(out
        .into_iter()
        .map(|m| m.expect("all joints resolved"))
        .collect())
}

/// Inverse binds for a scene-root skinned mesh, in glTF's Y-up,
/// **column-major f32 MAT4** accessor order. Input world frames are in
/// Aitna's Z-up rest-geometry coordinates and already include all parents.
/// Joint hierarchy/rest pose must match the actual exported glTF node tree.
pub fn gltf_inverse_binds(rest_world: &[Mat4]) -> Result<Vec<[f32; 16]>, String> {
    let basis = Mat4::of([
        1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ]);
    let reverse = basis.ortho_inverse();
    inverse_binds(rest_world)?
        .iter()
        .map(|inv| {
            let m = basis.matmul(inv).matmul(&reverse);
            let mut columns = [0.0f32; 16];
            for row in 0..4 {
                for col in 0..4 {
                    let v = m.m[row * 4 + col];
                    if !v.is_finite() || v.abs() > f32::MAX as f64 {
                        return Err(
                            "skinning: inverse bind cannot be represented in glTF f32".into()
                        );
                    }
                    columns[col * 4 + row] = v as f32;
                }
            }
            Ok(columns)
        })
        .collect()
}

/// Engine-independent LBS over the entire normalized influence set.
/// A richer consumer is not bound by glTF's four-slot or u16 limitations.
pub fn evaluate_lbs_full(
    point: Vec3,
    weights: &[(usize, f64)],
    posed_world: &[Mat4],
    inverse_bind: &[Mat4],
) -> Result<Vec3, String> {
    if !finite_vec3(point) {
        return Err("skinning: non-finite rest point".into());
    }
    let mut out = [0.0; 3];
    let mut total = 0.0;
    for &(index, weight) in weights {
        if !weight.is_finite() || weight < 0.0 {
            return Err("skinning: invalid normalized influence".into());
        }
        if weight == 0.0 {
            continue;
        }
        let (Some(j), Some(inv)) = (posed_world.get(index), inverse_bind.get(index)) else {
            return Err(format!(
                "skinning: missing transform for joint index {index}"
            ));
        };
        if !j.m.iter().chain(inv.m.iter()).all(|v| v.is_finite()) {
            return Err(format!(
                "skinning: non-finite transform for joint index {index}"
            ));
        }
        let posed = j.matmul(inv).xform_point(point);
        for c in 0..3 {
            out[c] += weight * posed[c];
        }
        total += weight;
    }
    if (total - 1.0f64).abs() > 1e-5 || !finite_vec3(out) {
        return Err(format!("skinning: invalid normalized sample (sum {total})"));
    }
    Ok(out)
}

/// Portable linear-blend skinning oracle in rest/global geometry coordinates.
///
/// `posed_world[j] * inverse_bind[j]` is the deformation transform. The same
/// function is valid for neutral or animated poses, and is intentionally not a
/// glTF decoder or a renderer implementation.
pub fn evaluate_lbs(
    rest_point: Vec3,
    sample: SkinSample,
    posed_world: &[Mat4],
    inverse_bind: &[Mat4],
) -> Result<Vec3, String> {
    let weights: Vec<(usize, f64)> = (0..4)
        .map(|i| (usize::from(sample.joints[i]), f64::from(sample.weights[i])))
        .collect();
    evaluate_lbs_full(rest_point, &weights, posed_world, inverse_bind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::FRAC_PI_2;

    #[test]
    fn composed_spatial_masks_are_order_independent_at_rest() {
        let c = |value| WeightField::Constant { value };
        let terms = vec![c(1.0e16), c(1.0), c(2.0), c(3.0)];
        let forward = WeightField::Sum { terms: terms.clone() };
        let backward = WeightField::Sum { terms: terms.into_iter().rev().collect() };
        let point = [0.25, 0.5, 0.75];
        assert_eq!(forward.evaluate(point).unwrap(), backward.evaluate(point).unwrap());
        assert_eq!(forward.evaluate(point).unwrap(), 1.0e16 + 6.0);
        let product = WeightField::Product { factors: vec![c(1.0e-12), c(1.0e12), c(0.25)] };
        let reverse_product = WeightField::Product { factors: vec![c(0.25), c(1.0e12), c(1.0e-12)] };
        assert_eq!(product.evaluate(point).unwrap(), reverse_product.evaluate(point).unwrap());
        let displaced = DisplacementField { vector: [0.0, 0.0, 0.1], mask: forward };
        let displaced_reordered = DisplacementField { vector: [0.0, 0.0, 0.1], mask: backward };
        assert_eq!(displaced.evaluate(point).unwrap(), displaced_reordered.evaluate(point).unwrap());
    }

    fn names() -> Vec<String> {
        vec!["root".into(), "elbow".into()]
    }

    fn joint_pair() -> SkeletalBinding {
        let tip = WeightField::Ramp {
            axis: [1.0, 0.0, 0.0],
            start: 0.0,
            end: 2.0,
        };
        SkeletalBinding {
            influences: vec![
                JointInfluence {
                    joint: "root".into(),
                    field: WeightField::Complement {
                        of: Box::new(tip.clone()),
                    },
                },
                JointInfluence {
                    joint: "elbow".into(),
                    field: tip,
                },
            ],
        }
    }

    #[test]
    fn pose_response_factor_order_is_deterministic_and_uses_physical_coordinates() {
        let pose = std::collections::BTreeMap::from([
            ("elbow".to_owned(), 1.0),
            ("twist".to_owned(), 0.25),
            ("slide".to_owned(), 0.3),
        ]);
        let factors = vec![
            PoseFactor { joint: "elbow".into(), start: 0.0, end: 2.0 },
            PoseFactor { joint: "twist".into(), start: 0.0, end: 1.0 },
            PoseFactor { joint: "slide".into(), start: 0.0, end: 1.0 },
        ];
        let forward = PoseDriver { factors: factors.clone() }.evaluate(&pose).unwrap();
        let backward = PoseDriver { factors: factors.into_iter().rev().collect() }
            .evaluate(&pose).unwrap();
        assert_eq!(forward.to_bits(), backward.to_bits());
        assert!((forward - 0.0375).abs() < 1e-12);
        // Neither animation duration nor declared joint bounds is part of
        // this evaluation; only the resolved physical DOF values are inputs.
        let altered = std::collections::BTreeMap::from([
            ("elbow".to_owned(), 1.5),
            ("twist".to_owned(), 0.25),
            ("slide".to_owned(), 0.3),
        ]);
        assert!(PoseDriver { factors: vec![
            PoseFactor { joint: "elbow".into(), start: 0.0, end: 2.0 },
        ] }.evaluate(&altered).unwrap() > 0.5);
    }

    #[test]
    fn physical_response_extrapolation_is_explicit_and_uses_shared_ease() {
        let driver = PoseDriver { factors: vec![PoseFactor {
            joint: "elbow".into(), start: 0.0, end: 2.0,
        }] };
        let ease = crate::easing::family("linear", "inOut").unwrap();
        let pose = |q| std::collections::BTreeMap::from([("elbow".into(), q)]);
        for q in [0.0, 0.25, 1.0, 1.75, 2.0] {
            let p = pose(q);
            let hold = driver.evaluate_with_ease_and_extrapolation(
                &p, &ease, PoseExtrapolation::Hold).unwrap();
            let extend = driver.evaluate_with_ease_and_extrapolation(
                &p, &ease, PoseExtrapolation::Extend).unwrap();
            let error = driver.evaluate_with_ease_and_extrapolation(
                &p, &ease, PoseExtrapolation::Error).unwrap();
            assert!((hold - q / 2.0).abs() < 1e-12);
            assert_eq!(hold, extend);
            assert_eq!(hold, error);
        }
        for (q, held, extended) in [(-1.0, 0.0, -0.5), (3.0, 1.0, 1.5)] {
            let p = pose(q);
            assert_eq!(driver.evaluate_with_ease_and_extrapolation(
                &p, &ease, PoseExtrapolation::Hold).unwrap(), held);
            assert_eq!(driver.evaluate_with_ease_and_extrapolation(
                &p, &ease, PoseExtrapolation::Extend).unwrap(), extended);
            assert!(driver.evaluate_with_ease_and_extrapolation(
                &p, &ease, PoseExtrapolation::Error).unwrap_err()
                .contains("outside response interval"));
        }
        // Reverse intervals retain physical orientation and extrapolation.
        let reversed = PoseDriver { factors: vec![PoseFactor {
            joint: "elbow".into(), start: 2.0, end: 0.0,
        }] };
        assert_eq!(reversed.evaluate_with_ease_and_extrapolation(
            &pose(3.0), &ease, PoseExtrapolation::Extend).unwrap(), -0.5);
        assert_eq!(reversed.evaluate_with_ease_and_extrapolation(
            &pose(-1.0), &ease, PoseExtrapolation::Extend).unwrap(), 1.5);
        // A finite but very large physical pose is valid under Extend when
        // the shared Ease can evaluate it without overflow.
        assert!(driver.evaluate_with_ease_and_extrapolation(
            &pose(1.0e10), &ease, PoseExtrapolation::Extend).unwrap().is_finite());
    }

    #[test]
    fn physical_pose_responses_reuse_ease_and_ignore_clip_and_dof_bounds() {
        let driver = PoseDriver { factors: vec![PoseFactor {
            joint: "elbow".into(), start: 0.5, end: 2.5,
        }] };
        let sine = crate::easing::family("sine", "inOut").unwrap();
        let pose = std::collections::BTreeMap::from([("elbow".into(), 1.0)]);
        let expected = (sine)(0.25);
        assert!((driver.evaluate_with_ease(&pose, &sine).unwrap() - expected).abs() < 1e-12);
        assert!((driver.evaluate(&pose).unwrap() - 0.25).abs() < 1e-12);
        // Both clips may have entirely different durations, sweeps, or DOF
        // bounds. None is an input to the resolved physical-pose response.
        let same_pose_other_clip = std::collections::BTreeMap::from([("elbow".into(), 1.0)]);
        assert_eq!(driver.evaluate_with_ease(&pose, &sine).unwrap(),
                   driver.evaluate_with_ease(&same_pose_other_clip, &sine).unwrap());
        for (q, value) in [(0.0, 0.0), (0.5, 0.0), (2.5, 1.0), (3.5, 1.0)] {
            let p = std::collections::BTreeMap::from([("elbow".into(), q)]);
            assert!((driver.evaluate_with_ease(&p, &sine).unwrap() - value).abs() < 1e-12);
        }
        let active_rest = std::collections::BTreeMap::from([("elbow".into(), 1.0)]);
        let d = Deformation {
            skin: joint_pair(),
            correctives: vec![CorrectiveTarget {
                name: "bulge".into(),
                displacement: DisplacementField {
                    vector: [0.0, 0.1, 0.0],
                    mask: WeightField::Constant { value: 1.0 },
                },
                driver,
            }],
        };
        assert!(d.check_neutral(&active_rest).unwrap_err().contains("activates at rest"));
    }

    #[test]
    fn arbitrary_pose_evaluator_composes_sculpt_corrective_and_full_skin() {
        let sculpt = DisplacementField {
            vector: [0.0, 0.5, 0.0],
            mask: WeightField::Ramp { axis: [1.0, 0.0, 0.0], start: 0.0, end: 2.0 },
        };
        let corrective = CorrectiveTarget {
            name: "bulge".into(),
            displacement: DisplacementField {
                vector: [0.0, 0.0, 0.4],
                mask: WeightField::Ramp { axis: [1.0, 0.0, 0.0], start: 0.0, end: 2.0 },
            },
            driver: PoseDriver { factors: vec![PoseFactor {
                joint: "elbow".into(), start: 0.0, end: 2.0,
            }] },
        };
        let deformation = Deformation { skin: joint_pair(), correctives: vec![corrective] };
        let pose = std::collections::BTreeMap::from([("elbow".into(), 1.0)]);
        let frames = vec![Mat4::IDENT; 2];
        for divisions in [8, 64] {
            for i in 0..=divisions {
                let x = 2.0 * i as f64 / divisions as f64;
                let actual = deformation.evaluate_pose_at(
                    [x, 0.0, 0.0], std::slice::from_ref(&sculpt),
                    &pose, &names(), &frames, &frames,
                ).unwrap();
                // Both spatial fields read x, not x after displacement.
                assert!((actual[0] - x).abs() < 1e-12);
                assert!((actual[1] - 0.25 * x).abs() < 1e-12);
                assert!((actual[2] - 0.1 * x).abs() < 1e-12);
            }
        }
        let other_clip_same_pose = deformation.evaluate_pose_at(
            [1.0, 0.0, 0.0], &[sculpt], &pose, &names(), &frames, &frames,
        ).unwrap();
        assert!((other_clip_same_pose[2] - 0.1).abs() < 1e-12);
        assert!(deformation.evaluate_pose_at(
            [1.0, 0.0, 0.0], &[], &pose, &names(), &frames[..1], &frames,
        ).unwrap_err().contains("counts disagree"));
    }

    #[test]
    fn completed_rest_export_path_matches_full_pose_engine_without_double_sculpt() {
        let sculpt = DisplacementField {
            vector: [0.0, 0.4, 0.0],
            mask: WeightField::Ramp { axis: [1.0, 0.0, 0.0], start: 0.0, end: 2.0 },
        };
        let corrective = CorrectiveTarget {
            name: "elbow_volume".into(),
            displacement: DisplacementField {
                vector: [0.0, 0.0, 0.3],
                mask: WeightField::Ramp { axis: [1.0, 0.0, 0.0], start: 0.0, end: 2.0 },
            },
            driver: PoseDriver { factors: vec![PoseFactor {
                joint: "elbow".into(), start: 0.0, end: 2.0,
            }] },
        };
        let deformation = Deformation { skin: joint_pair(), correctives: vec![corrective] };
        let neutral = std::collections::BTreeMap::from([("elbow".into(), 0.0)]);
        let flexed = std::collections::BTreeMap::from([("elbow".into(), 1.0)]);
        let bind = vec![Mat4::IDENT; 2];
        let posed = vec![Mat4::IDENT, Mat4::translate([0.0, 0.0, 0.8])];
        for divisions in [8, 64] {
            for i in 0..=divisions {
                let address = [2.0 * i as f64 / divisions as f64, 0.0, 0.0];
                let completed = complete_rest_fields(address, std::slice::from_ref(&sculpt)).unwrap();
                let full = deformation.evaluate_pose_at(address, std::slice::from_ref(&sculpt),
                    &flexed, &names(), &posed, &bind).unwrap();
                let export = deformation.evaluate_completed_pose_at(completed, address,
                    &flexed, &names(), &posed, &bind).unwrap();
                for k in 0..3 {
                    assert!((full[k] - export[k]).abs() < 1e-12,
                        "sample {i}, component {k}: {full:?} != {export:?}");
                }
                // At bind pose, morph weight is zero and the completed rest
                // surface is preserved. A second sculpt application would fail.
                let rest = deformation.evaluate_completed_pose_at(completed, address,
                    &neutral, &names(), &bind, &bind).unwrap();
                for k in 0..3 {
                    assert!((rest[k] - completed[k]).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn fields_are_resolution_independent_and_normalized() {
        let b = joint_pair();
        let middle = b.sample([1.0, 0.0, 0.0], &names()).unwrap();
        assert_eq!(middle.joints[..2], [0, 1]);
        assert_eq!(middle.weights[..2], [0.5, 0.5]);
        assert_eq!(
            b.sample_points(&[[1.0, 0.0, 0.0]], &names()).unwrap()[0],
            middle
        );
        let refined = [
            [0.0, 0.0, 0.0],
            [0.5, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.5, 0.0, 0.0],
            [2.0, 0.0, 0.0],
        ];
        assert_eq!(b.sample_points(&refined, &names()).unwrap()[2], middle);
        assert_eq!(b.sample([0.0, 0.0, 0.0], &names()).unwrap().weights[0], 1.0);
        let end = b.sample([2.0, 0.0, 0.0], &names()).unwrap();
        assert_eq!(end.joints[0], 1);
        assert_eq!(end.weights[0], 1.0);
    }

    #[test]
    fn invalid_bindings_fail_closed() {
        let mut b = joint_pair();
        b.influences[1].joint = "missing".into();
        assert!(b
            .sample([0.0; 3], &names())
            .unwrap_err()
            .contains("unknown"));
        b.influences[1].joint = "root".into();
        assert!(b
            .sample([0.0; 3], &names())
            .unwrap_err()
            .contains("duplicate"));
        let empty = SkeletalBinding {
            influences: vec![JointInfluence {
                joint: "root".into(),
                field: WeightField::Constant { value: 0.0 },
            }],
        };
        assert!(empty
            .sample([0.0; 3], &names())
            .unwrap_err()
            .contains("no positive"));
        let negative = SkeletalBinding {
            influences: vec![JointInfluence {
                joint: "root".into(),
                field: WeightField::Constant { value: -1.0 },
            }],
        };
        assert!(negative
            .sample([0.0; 3], &names())
            .unwrap_err()
            .contains("negative"));
        let zero_axis = WeightField::Ramp {
            axis: [0.0; 3],
            start: 0.0,
            end: 1.0,
        };
        assert!(zero_axis.evaluate([0.0; 3]).unwrap_err().contains("axis"));
        let five = SkeletalBinding {
            influences: (0..5)
                .map(|i| JointInfluence {
                    joint: format!("joint{i}"),
                    field: WeightField::Constant { value: 1.0 },
                })
                .collect(),
        };
        let ids = (0..5).map(|i| format!("joint{i}")).collect::<Vec<_>>();
        let rich = five.weights([0.0; 3], &ids).unwrap();
        assert_eq!(rich.len(), 5);
        assert!(rich.iter().all(|(_, weight)| (*weight - 0.2).abs() < 1e-12));
        let world = vec![Mat4::IDENT; 5];
        let inv = inverse_binds(&world).unwrap();
        let posed = evaluate_lbs_full([1.0, 2.0, 3.0], &rich, &world, &inv).unwrap();
        for (a, b) in posed.into_iter().zip([1.0, 2.0, 3.0]) {
            assert!((a - b).abs() < 1e-12);
        }
        assert!(five.sample([0.0; 3], &ids).unwrap_err().contains("four"));
    }

    #[test]
    fn gltf_lowering_rejects_underflow_instead_of_dropping_active_joint() {
        let ids = vec!["dominant".into(), "tiny".into()];
        let binding = SkeletalBinding {
            influences: vec![
                JointInfluence {
                    joint: "dominant".into(),
                    field: WeightField::Constant { value: 1.0 },
                },
                JointInfluence {
                    joint: "tiny".into(),
                    field: WeightField::Constant { value: 1e-50 },
                },
            ],
        };
        let full = binding.weights([0.0; 3], &ids).unwrap();
        assert_eq!(full.len(), 2);
        assert!(full[1].1 > 0.0);
        let err = binding.sample([0.0; 3], &ids).unwrap_err();
        assert!(err.contains("underflows glTF f32"), "{err}");
        assert!(err.contains("tiny"), "{err}");
    }

    #[test]
    fn instance_qualified_joint_palette_never_silently_aliases() {
        let ids = vec![
            "left/elbow".to_owned(),
            "right/elbow".to_owned(),
        ];
        let left = SkeletalBinding {
            influences: vec![JointInfluence {
                joint: "left/elbow".into(),
                field: WeightField::Constant { value: 1.0 },
            }],
        };
        let right = SkeletalBinding {
            influences: vec![JointInfluence {
                joint: "right/elbow".into(),
                field: WeightField::Constant { value: 1.0 },
            }],
        };
        let point = [2.0, 0.0, 0.0];
        assert_eq!(left.sample(point, &ids).unwrap().joints[0], 0);
        assert_eq!(right.sample(point, &ids).unwrap().joints[0], 1);
        // Independent instance poses must not leak into the other instance.
        let posed = vec![
            Mat4::translate([1.0, 0.0, 0.0]),
            Mat4::translate([0.0, 2.0, 0.0]),
        ];
        let inv = vec![Mat4::IDENT; 2];
        assert_eq!(evaluate_lbs(point, left.sample(point, &ids).unwrap(), &posed, &inv).unwrap(), [3.0, 0.0, 0.0]);
        assert_eq!(evaluate_lbs(point, right.sample(point, &ids).unwrap(), &posed, &inv).unwrap(), [2.0, 2.0, 0.0]);

        // An unresolved local name must be diagnosed rather than matched by
        // suffix. Likewise, a duplicate palette must fail even if only one
        // of its entries is referenced.
        let local = SkeletalBinding {
            influences: vec![JointInfluence {
                joint: "elbow".into(),
                field: WeightField::Constant { value: 1.0 },
            }],
        };
        assert!(local.sample(point, &ids).unwrap_err().contains("unknown joint"));
        let duplicate_ids = vec!["left/elbow".into(), "left/elbow".into()];
        assert!(left.sample(point, &duplicate_ids).unwrap_err().contains("duplicate joint identity"));
        assert!(left.weights(point, &duplicate_ids).unwrap_err().contains("duplicate joint identity"));
    }

    #[test]
    fn rest_joint_worlds_reject_duplicate_names_before_animation_baking() {
        use crate::rigmath::{Joint, JointKind};
        let root = Joint {
            id: "instance/elbow".into(),
            kind: JointKind::Hinge,
            pivot: [0.0; 3],
            axis: [0.0, 0.0, 1.0],
            path_pieces: None,
            parent: None,
            rest: 0.0,
        };
        let mut duplicate = root.clone();
        duplicate.pivot = [100.0, 0.0, 0.0];
        let err = rest_joint_worlds(&[root.clone(), duplicate]).unwrap_err();
        assert!(err.contains("duplicate joint identity 'instance/elbow'"));

        let mut independent = root;
        independent.id = "other/elbow".into();
        independent.pivot = [2.0, 0.0, 0.0];
        let worlds = rest_joint_worlds(&[independent]).unwrap();
        assert_eq!(worlds.len(), 1);
    }

    #[test]
    fn qualified_instance_hierarchies_have_independent_rest_frames() {
        use crate::rigmath::{Joint, JointKind};
        let make = |id: &str, parent: Option<&str>, pivot: Vec3| Joint {
            id: id.into(),
            kind: JointKind::Hinge,
            pivot,
            axis: [0.0, 0.0, 1.0],
            path_pieces: None,
            parent: parent.map(str::to_owned),
            rest: 0.0,
        };
        let joints = [
            make("left/root", None, [1.0, 0.0, 0.0]),
            make("left/elbow", Some("left/root"), [2.0, 0.0, 0.0]),
            make("right/root", None, [10.0, 0.0, 0.0]),
            make("right/elbow", Some("right/root"), [11.0, 0.0, 0.0]),
        ];
        let worlds = rest_joint_worlds(&joints).unwrap();
        let ibm = inverse_binds(&worlds).unwrap();
        for (i, expected) in [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [10.0, 0.0, 0.0], [11.0, 0.0, 0.0]]
            .into_iter()
            .enumerate()
        {
            let transformed = worlds[i].matmul(&ibm[i]).xform_point(expected);
            for (actual, wanted) in transformed.into_iter().zip(expected) {
                assert!((actual - wanted).abs() < 1e-10);
            }
        }
        let mut broken = joints.to_vec();
        broken[3].parent = Some("left/missing".into());
        assert!(rest_joint_worlds(&broken).unwrap_err().contains("unknown parent"));
        broken[3].parent = Some("right/elbow".into());
        assert!(rest_joint_worlds(&broken).unwrap_err().contains("cycle"));
    }

    #[test]
    fn bind_pose_may_have_nonzero_rest_rotation() {
        let rest_world = vec![
            Mat4::IDENT,
            Mat4::translate([1.0, 0.0, 0.0]).matmul(&Mat4::rot('z', FRAC_PI_2)),
        ];
        let inv = inverse_binds(&rest_world).unwrap();
        let p = [2.0, 0.0, 0.0];
        let binding = SkeletalBinding {
            influences: vec![JointInfluence {
                joint: "elbow".into(),
                field: WeightField::Constant { value: 1.0 },
            }],
        };
        let s = binding.sample(p, &names()).unwrap();
        let neutral = evaluate_lbs(p, s, &rest_world, &inv).unwrap();
        assert!(neutral.iter().zip(p).all(|(a, b)| (*a - b).abs() < 1e-10));
        let posed = vec![
            Mat4::IDENT,
            Mat4::translate([1.0, 0.0, 0.0]).matmul(&Mat4::rot('z', std::f64::consts::PI)),
        ];
        let rotated = evaluate_lbs(p, s, &posed, &inv).unwrap();
        assert!((rotated[0] - 1.0).abs() < 1e-9);
        assert!((rotated[1] - 1.0).abs() < 1e-9);
    }

    #[test]
    fn corner_expansion_preserves_material_sorted_vertex_influences() {
        let b = joint_pair();
        let points = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let shared = b.sample_points(&points, &names()).unwrap();
        let tris = [[0, 1, 2], [2, 1, 0]];
        // A material writer can output the second triangle first.
        let corners = samples_for_corners(&shared, &tris, &[1, 0]).unwrap();
        assert_eq!(corners.len(), 6);
        assert_eq!(corners[0], shared[2]);
        assert_eq!(corners[1], shared[1]);
        assert_eq!(corners[2], shared[0]);
        assert_eq!(corners[3], shared[0]);
        assert!(samples_for_corners(&shared, &tris, &[2]).is_err());
        assert!(samples_for_corners(&shared[..2], &tris, &[0]).is_err());
    }

    #[test]
    fn gltf_inverse_binds_use_y_up_column_major_coordinates() {
        let bind = gltf_inverse_binds(&[Mat4::translate([0.0, 0.0, 2.0])]).unwrap();
        assert_eq!(bind.len(), 1);
        assert_eq!(bind[0][12], 0.0);
        assert_eq!(bind[0][13], -2.0);
        assert_eq!(bind[0][14], 0.0);
        assert_eq!(bind[0][15], 1.0);
    }

    #[test]
    fn gltf_inverse_binds_round_trip_rotated_and_translated_rest_frames() {
        // Decode the exported column-major f32 accessor independently, then
        // apply the Y-up basis to the original rest frames. This catches
        // transpose mistakes hidden by translation-only bind tests.
        let basis = Mat4::of([
            1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, -1.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ]);
        let reverse = basis.ortho_inverse();
        let worlds = [
            Mat4::translate([1.25, -2.0, 3.5])
                .matmul(&Mat4::rot('z', FRAC_PI_2)),
            Mat4::translate([-4.0, 1.0, 0.5])
                .matmul(&Mat4::rot('x', FRAC_PI_2)),
        ];
        let exported = gltf_inverse_binds(&worlds).unwrap();
        for (world, columns) in worlds.iter().zip(exported) {
            let mut row_major = [0.0; 16];
            for row in 0..4 {
                for col in 0..4 {
                    row_major[row * 4 + col] = f64::from(columns[col * 4 + row]);
                }
            }
            let decoded = Mat4::of(row_major);
            let gltf_world = basis.matmul(world).matmul(&reverse);
            for point in [[0.0, 0.0, 0.0], [2.0, -1.0, 3.0]] {
                let restored = gltf_world.matmul(&decoded).xform_point(point);
                for (actual, expected) in restored.into_iter().zip(point) {
                    assert!((actual - expected).abs() < 2e-6);
                }
            }
        }
    }

    #[test]
    fn pose_response_saturates_at_extreme_physical_coordinates() {
        use std::collections::BTreeMap;
        let mut driver = PoseDriver { factors: vec![PoseFactor {
            joint: "elbow".into(), start: -1.0, end: 1.0,
        }] };
        for (q, expected) in [(f64::MAX, 1.0), (-f64::MAX, 0.0),
                              (0.0, 0.5)] {
            let pose = BTreeMap::from([("elbow".to_string(), q)]);
            assert_eq!(driver.evaluate(&pose).unwrap(), expected);
        }
        driver.factors[0].start = 1.0;
        driver.factors[0].end = -1.0;
        for (q, expected) in [(f64::MAX, 0.0), (-f64::MAX, 1.0),
                              (0.0, 0.5)] {
            let pose = BTreeMap::from([("elbow".to_string(), q)]);
            assert_eq!(driver.evaluate(&pose).unwrap(), expected);
        }
    }

    #[test]
    fn additive_correctives_are_neutral_at_rest_and_pose_driven() {
        use std::collections::BTreeMap;
        let mut q = BTreeMap::from([("elbow".into(), 0.0), ("twist".into(), 0.0)]);
        let corrective = CorrectiveTarget {
            name: "elbow_bulge".into(),
            displacement: DisplacementField {
                vector: [0.0, 0.2, 0.0],
                mask: WeightField::Ramp {
                    axis: [1.0, 0.0, 0.0],
                    start: 0.0,
                    end: 1.0,
                },
            },
            driver: PoseDriver {
                factors: vec![
                    PoseFactor {
                        joint: "elbow".into(),
                        start: 0.0,
                        end: 2.0,
                    },
                    PoseFactor {
                        joint: "twist".into(),
                        start: 0.0,
                        end: 1.0,
                    },
                ],
            },
        };
        let deformation = Deformation {
            skin: joint_pair(),
            correctives: vec![corrective],
        };
        deformation.check_neutral(&q).unwrap();
        assert_eq!(
            deformation.corrected_point([1.0, 0.0, 0.0], &q).unwrap(),
            [1.0, 0.0, 0.0]
        );
        q.insert("elbow".into(), 1.0);
        q.insert("twist".into(), 0.5);
        let point = deformation.corrected_point([1.0, 0.0, 0.0], &q).unwrap();
        assert!((point[1] - 0.05).abs() < 1e-12);
        let mut bad = q.clone();
        bad.insert("elbow".into(), 2.0);
        bad.insert("twist".into(), 1.0);
        assert!(deformation
            .check_neutral(&bad)
            .unwrap_err()
            .contains("activates at rest"));
        q.remove("twist");
        assert!(deformation.corrected_point([1.0, 0.0, 0.0], &q).is_err());
    }

    #[test]
    fn full_influence_oracle_preserves_five_independent_joint_contributions() {
        // Five active influences are valid in the authored value model even
        // though the initial glTF consumer only supports four slots.
        let ids: Vec<String> = (0..5).map(|i| format!("joint{i}")).collect();
        let binding = SkeletalBinding {
            influences: (0..5)
                .map(|i| JointInfluence {
                    joint: ids[i].clone(),
                    field: WeightField::Constant {
                        value: (i + 1) as f64,
                    },
                })
                .collect(),
        };
        let point = [0.5, -1.0, 2.0];
        let weights = binding.weights(point, &ids).unwrap();
        assert_eq!(weights.len(), 5);
        assert!(binding.sample(point, &ids).unwrap_err().contains("four"));

        let posed: Vec<Mat4> = (0..5)
            .map(|i| Mat4::translate([f64::from(i), f64::from(i * i), 0.0]))
            .collect();
        let inverse_bind = vec![Mat4::IDENT; 5];
        let result = evaluate_lbs_full(point, &weights, &posed, &inverse_bind).unwrap();
        let denominator: f64 = (1..=5).map(f64::from).sum();
        let dx: f64 = (0..5).map(|i| f64::from((i + 1) * i)).sum::<f64>() / denominator;
        let dy: f64 = (0..5).map(|i| f64::from((i + 1) * i * i)).sum::<f64>() / denominator;
        for (actual, expected) in result.into_iter().zip([point[0] + dx, point[1] + dy, point[2]]) {
            assert!((actual - expected).abs() < 1e-12);
        }
    }

    #[test]
    fn smoothstep_field_is_shared_by_skin_and_rest_displacement() {
        let mask = WeightField::Smoothstep {
            of: Box::new(WeightField::Ramp {
                axis: [1.0, 0.0, 0.0], start: 0.0, end: 1.0,
            }),
        };
        let sculpt = DisplacementField { vector: [0.0, 0.02, 0.0], mask: mask.clone() };
        for (x, expected) in [(0.0, 0.0), (0.25, 0.15625), (0.5, 0.5), (0.75, 0.84375), (1.0, 1.0)] {
            let p = [x, 0.0, 0.0];
            assert!((mask.evaluate(p).unwrap() - expected).abs() < 1e-12);
            assert!((sculpt.evaluate(p).unwrap()[1] - 0.02 * expected).abs() < 1e-12);
        }
        assert!(WeightField::Smoothstep {
            of: Box::new(WeightField::Constant { value: 1.2 }),
        }.evaluate([0.0; 3]).unwrap_err().contains("unit-interval"));
    }

    #[test]
    fn corrective_sum_is_source_order_independent_and_compensated() {
        use std::collections::BTreeMap;
        let pose = BTreeMap::from([("elbow".to_string(), 1.0)]);
        let make = |name: &str, magnitude: f64| CorrectiveTarget {
            name: name.into(),
            displacement: DisplacementField {
                vector: [magnitude, 0.0, 0.0],
                mask: WeightField::Constant { value: 1.0 },
            },
            driver: PoseDriver {
                factors: vec![PoseFactor {
                    joint: "elbow".into(), start: 0.0, end: 1.0,
                }],
            },
        };
        // An ordinary left-to-right sum loses the small term.
        let a = make("a", 1e16);
        let b = make("b", 1.0);
        let c = make("c", -1e16);
        let mut d = Deformation {
            skin: joint_pair(),
            correctives: vec![c.clone(), a.clone(), b.clone()],
        };
        let first = d.corrected_point([0.0; 3], &pose).unwrap();
        d.correctives = vec![b, c, a];
        assert_eq!(first, d.corrected_point([0.0; 3], &pose).unwrap());
        assert_eq!(first[0], 1.0);
        // Corrective identity is metadata, not part of additive field algebra.
        // Rename all three targets to deliberately reverse their lexical order.
        d.correctives[0].name = "z".into();
        d.correctives[1].name = "m".into();
        d.correctives[2].name = "a".into();
        assert_eq!(first, d.corrected_point([0.0; 3], &pose).unwrap());
    }

    #[test]
    fn singular_rest_and_unbalanced_samples_fail() {
        assert!(inverse_binds(&[Mat4::scale([1.0, 0.0, 1.0])])
            .unwrap_err()
            .contains("non-invertible"));
        let bad = SkinSample {
            joints: [0; 4],
            weights: [0.25, 0.0, 0.0, 0.0],
        };
        assert!(evaluate_lbs([0.0; 3], bad, &[Mat4::IDENT], &[Mat4::IDENT])
            .unwrap_err()
            .contains("normalized"));
    }
}

#[cfg(test)]
mod rest_displacement_stage_tests {
    use super::*;

    #[test]
    fn displacement_is_sampled_on_stable_original_rest_domain() {
        let sculpt = DisplacementField {
            vector: [0.2, 0.0, 0.0],
            mask: WeightField::Ramp {
                axis: [0.0, 0.0, 1.0], start: 0.0, end: 1.0,
            },
        };
        for divisions in [8, 64] {
            for i in 0..=divisions {
                let z = i as f64 / divisions as f64;
                let original = [0.0, 0.0, z];
                let completed = sculpt.apply_rest(original).unwrap();
                assert!((completed[0] - 0.2 * z).abs() < 1e-12);
                assert_eq!(completed[2], z);
                // A second consumer samples the original chart address, not
                // the displaced point or a tessellation-dependent vertex id.
                assert!((sculpt.mask.evaluate(original).unwrap() - z).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn overlapping_sculpt_fields_are_order_independent_and_keep_chart_address() {
        let field = |x| DisplacementField {
            vector: [x, 0.0, 0.0],
            mask: WeightField::Ramp {
                axis: [0.0, 0.0, 1.0], start: 0.0, end: 1.0,
            },
        };
        let fields = vec![field(1e16), field(1.0), field(-1e16)];
        for divisions in [8, 64] {
            for i in 0..=divisions {
                let z = i as f64 / divisions as f64;
                let p = [0.0, 0.0, z];
                let forward = complete_rest_fields(p, &fields).unwrap();
                let reverse = complete_rest_fields(p, &fields.iter().cloned().rev().collect::<Vec<_>>()).unwrap();
                assert_eq!(forward, reverse);
                assert!((forward[0] - z).abs() < 1e-12);
                assert_eq!(forward[2], z);
                assert!((fields[1].mask.evaluate(p).unwrap() - z).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn rest_completion_rejects_overflow_without_reparameterization() {
        let sculpt = DisplacementField {
            vector: [f64::MAX, 0.0, 0.0],
            mask: WeightField::Constant { value: 1.0 },
        };
        assert!(sculpt.apply_rest([f64::MAX, 0.0, 0.0]).is_err());
    }
}

#[cfg(test)]
mod completed_rest_corrective_address_tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn corrected_point_at_uses_original_chart_address_after_sculpt() {
        let deformation = Deformation {
            skin: SkeletalBinding { influences: vec![] },
            correctives: vec![CorrectiveTarget {
                name: "elbow".into(),
                displacement: DisplacementField {
                    vector: [0.0, 0.0, -0.2],
                    mask: WeightField::Ramp {
                        axis: [1.0, 0.0, 0.0], start: 0.0, end: 1.0,
                    },
                },
                driver: PoseDriver { factors: vec![PoseFactor {
                    joint: "elbow".into(), start: 0.0, end: 1.0,
                }] },
            }],
        };
        let pose = BTreeMap::from([("elbow".to_string(), 1.0)]);
        for divisions in [8, 64] {
            for index in 0..=divisions {
                let x = index as f64 / divisions as f64;
                let original = [x, 0.0, 0.0];
                let sculpted = [x + 0.2, 0.0, 0.0];
                let actual = deformation.corrected_point_at(sculpted, original, &pose).unwrap();
                assert!((actual[2] + 0.2 * x).abs() < 1e-12);
                assert!((actual[0] - sculpted[0]).abs() < 1e-12);
            }
        }
        assert!(deformation.corrected_point_at(
            [0.2, 0.0, 0.0], [f64::NAN, 0.0, 0.0], &pose
        ).is_err());
    }
}
