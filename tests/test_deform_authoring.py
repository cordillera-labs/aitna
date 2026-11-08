"""Source -> Python reference IR regression for experimental anatomy bindings."""
from pathlib import Path
import unittest

from aitna import ast as A
from aitna.parser_postfreeze import parse
from aitna.deform_authoring import lower_binding
from aitna.ir import compile_ir

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "aitna/eval/programs/anatomy_deform"
COUNTS = {
    "human_arm": 2,
    "human_forearm_twist": 3,
    "human_leg": 3,
    "quadruped_fore": 3,
    "quadruped_hind": 3,
    "raptor_tail": 4,
}


class AuthoredDeformationTests(unittest.TestCase):

    def test_python_adapters_reject_duplicate_resolved_palette(self):
        from aitna.deform_authoring import lower_corrective
        from aitna.parser_postfreeze import parse
        # The authored field is valid; the resolved palette is not.
        source = """duplicate = shape {
          part tissue = cube((0.1,0.1,0.1))
          part guide = cube((0.05,0.05,0.05))
          anchor pivot = axis(segment((0,0,0),(0,0,1)))
          joint elbow = hinge guide to:pivot -> bend: angle in 0..2 rest: 0
          deform tissue with:weights(elbow:1)
        }"""
        shape = next(n for n in parse(source) if isinstance(n, A.ShapeDef))
        binding = next(n for n in shape.body if isinstance(n, A.DeformStmt))
        with self.assertRaisesRegex(ValueError, "duplicate resolved joint"):
            lower_binding(binding.weights, ["elbow", "elbow"])

    def test_compound_corrective_rest_neutrality_matches_rust_product(self):
        from aitna.deform_authoring import lower_corrective
        source = """compound = shape {
          part tissue = cube((0.1,0.1,0.1))
          part guide = cube((0.05,0.05,0.05))
          anchor pivot = axis(segment((0,0,0),(0,0,1)))
          joint elbow = hinge guide to:pivot -> bend: angle in 0..3 rest: 0
          joint wrist = hinge guide to:pivot -> twist: angle in 0..3 rest: 0
          correct bulge on:tissue with:displacement(vector:(0,0.1,0), mask:1) when:(activate(elbow, over:0..2) * activate(wrist, over:1..2))
        }"""
        shape = next(n for n in parse(source) if isinstance(n, A.ShapeDef))
        stmt = next(n for n in shape.body if isinstance(n, A.CorrectStmt))
        joints = ["elbow", "wrist"]
        # Elbow is active but wrist is neutral: the product is zero.
        result = lower_corrective("bulge", stmt.field, stmt.response,
                                  joints, {"elbow": 1.0, "wrist": 0.0})
        self.assertEqual(len(result["driver"]["factors"]), 2)
        with self.assertRaisesRegex(ValueError, "activates at resolved rest pose"):
            lower_corrective("bulge", stmt.field, stmt.response,
                             joints, {"elbow": 1.0, "wrist": 1.5})
        with self.assertRaisesRegex(ValueError, "missing resolved rest coordinate"):
            lower_corrective("bulge", stmt.field, stmt.response,
                             joints, {"elbow": 1.0})

    def test_field_sculpted_arm_source_roundtrips_additive_rest_fields(self):
        path = ROOT / "tools/research/quality_fixtures/field_sculpted_arm.aitna"
        nodes = parse(path.read_text(encoding="utf-8"))
        shape = next(s for s in nodes if isinstance(s, A.ShapeDef))
        displacements = [s for s in shape.body if isinstance(s, A.DisplaceStmt)]
        self.assertEqual(len(displacements), 14)
        compiled = compile_ir(shape, program=nodes)
        tissue = next(p for p in compiled.parts if p.id == "tissue")
        self.assertEqual(len(tissue.rest_displacements), 14)
        for field in tissue.rest_displacements:
            self.assertEqual(len(field["vector"]), 3)
            self.assertEqual(field["mask"]["kind"], "product")
        self.assertIsNotNone(tissue.deformation)
        self.assertEqual(len(tissue.deformation["correctives"]), 3)
        self.assertEqual({t["name"] for t in tissue.deformation["correctives"]},
                         {"elbow_outer_volume", "elbow_inner_fold", "elbow_posterior_cap"})
        from aitna.ir import asset_to_json, asset_from_json
        decoded = asset_from_json(asset_to_json(compiled))
        expected = next(p.rest_displacements for p in decoded.parts if p.id == "tissue")
        self.assertEqual(expected, tissue.rest_displacements)

    def test_six_source_files_compile_to_continuous_skin_ir(self):
        for name, count in COUNTS.items():
            with self.subTest(fixture=name):
                path = FIXTURES / (name + ".aitna")
                nodes = parse(path.read_text(encoding="utf-8"))
                shape = next(x for x in nodes if isinstance(x, A.ShapeDef) and x.name == name)
                bindings = [s for s in shape.body if isinstance(s, A.DeformStmt)]
                self.assertEqual(len(bindings), 1, name)
                direct_joints = {s.name for s in shape.body if isinstance(s, A.JointStmt)}
                self.assertEqual(len(direct_joints), count)
                authored = lower_binding(bindings[0].weights, direct_joints)
                self.assertEqual(len(authored["skin"]["influences"]), count)
                # A count-only check misses duplicated joints or DOF-label
                # substitution, either of which breaks animated skinning.
                influence_ids = [entry["joint"] for entry in authored["skin"]["influences"]]
                self.assertEqual(len(influence_ids), len(set(influence_ids)))
                self.assertEqual(set(influence_ids), direct_joints)
                self.assertTrue(all(x["field"]["kind"] in {"ramp", "complement", "product"}
                                    for x in authored["skin"]["influences"]))
                compiled = compile_ir(shape, program=nodes)
                tissue = next(p for p in compiled.parts if p.id == "tissue")
                self.assertEqual(tissue.deformation, authored)
                self.assertEqual(tissue.owner, None)

    def test_anatomy_fixtures_animate_joint_ids_not_independent_dof_labels(self):
        # Check the actual authored fixtures, not only synthetic one-joint
        # examples. A channel that resolves only to a DOF label would export
        # as static geometry even though its source looks animated.
        for name in COUNTS:
            with self.subTest(fixture=name):
                nodes = parse((FIXTURES / (name + ".aitna")).read_text(encoding="utf-8"))
                shape = next(x for x in nodes if isinstance(x, A.ShapeDef) and x.name == name)
                compiled = compile_ir(shape, program=nodes)
                joint_ids = {joint.id for joint in compiled.joints}
                self.assertEqual(len(joint_ids), COUNTS[name])
                self.assertTrue(compiled.channels, "fixture has no animation channels")
                channel_names = [channel.name for channel in compiled.channels]
                self.assertEqual(len(channel_names), len(set(channel_names)))
                for channel in compiled.channels:
                    self.assertIn(channel.name, joint_ids)
                    self.assertIsNotNone(channel.period)
                    self.assertGreater(float(channel.period), 0)

    def test_independent_dof_label_is_not_an_animation_target(self):
        src = """mistarget = shape {
          part tissue = box((0,0,0), (1,1,1))
          part guide = box((0,0,0), (0.1,0.1,0.1))
          anchor pivot = axis(segment((0,0,0), (0,0,1)))
          joint elbow = hinge guide to:pivot -> bend: angle in 0..1 rest: 0
          deform tissue with:weights(elbow: 1)
          animate bend pingpong period: 2
        }"""
        nodes = parse(src)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        with self.assertRaisesRegex(ValueError, "E-ANIM-DOF-TARGET.*elbow"):
            compile_ir(shape, program=nodes)
        valid = src.replace("animate bend", "animate elbow")
        nodes = parse(valid)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        self.assertEqual(compile_ir(shape, program=nodes).channels[0].name, "elbow")

    def test_multiple_independent_dof_candidates_are_rejected(self):
        # Two independent joints may use the same DOF label; neither is an
        # alias for an animation target. The diagnostic must name both.
        src = """ambiguous = shape {
          part tissue = cube((0.1, 0.1, 0.1))
          part upper = cube((0.05, 0.05, 0.05))
          part lower = cube((0.05, 0.05, 0.05))
          anchor pivot = axis(segment((0,0,0), (0,0,1)))
          joint elbow = hinge upper to:pivot -> bend: angle in 0..1 rest: 0
          joint knee = hinge lower to:pivot -> bend: angle in 0..1 rest: 0
          deform tissue with:weights(elbow: 0.5, knee: 0.5)
          animate bend pingpong period: 2
        }"""
        nodes = parse(src)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        with self.assertRaisesRegex(ValueError, "E-ANIM-DOF-TARGET.*elbow, knee"):
            compile_ir(shape, program=nodes)

    def test_mistargeted_dof_rejected_without_deformation_binding(self):
        # A wrong animation target is a semantic error even for a rigid
        # scene: it must not silently become a non-joint geometry channel.
        src = """rigid_mistarget = shape {
          part guide = cube((0.05, 0.05, 0.05))
          anchor pivot = axis(segment((0,0,0), (0,0,1)))
          joint elbow = hinge guide to:pivot -> bend: angle in 0..1 rest: 0
          animate bend pingpong period: 2
        }"""
        nodes = parse(src)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        with self.assertRaisesRegex(ValueError, "E-ANIM-DOF-TARGET.*elbow"):
            compile_ir(shape, program=nodes)

    def test_joint_identity_wins_over_another_joints_dof_label(self):
        # A real joint named "bend" is a valid target even when another
        # independent joint happens to call its DOF "bend". The diagnostic
        # must not reject a resolved joint identity based on a label collision.
        src = """joint_name_collision = shape {
          part upper = cube((0.05, 0.05, 0.05))
          part lower = cube((0.05, 0.05, 0.05))
          anchor pivot = axis(segment((0,0,0), (0,0,1)))
          joint elbow = hinge upper to:pivot -> bend: angle in 0..1 rest: 0
          joint bend = hinge lower to:pivot -> flex: angle in 0..1 rest: 0
          animate bend pingpong period: 2
        }"""
        nodes = parse(src)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        compiled = compile_ir(shape, program=nodes)
        self.assertIn("bend", {j.id for j in compiled.joints})
        self.assertEqual(compiled.channels[0].name, "bend")

    def test_shared_independent_dof_labels_keep_distinct_joint_channels(self):
        # Independent DOF labels may coincide, but joint IDs remain separate
        # animation identities. Neither channel may be collapsed or aliased.
        src = """distinct = shape {
          part upper = cube((0.05, 0.05, 0.05))
          part lower = cube((0.05, 0.05, 0.05))
          anchor pivot = axis(segment((0,0,0), (0,0,1)))
          joint elbow = hinge upper to:pivot -> bend: angle in 0..1 rest: 0
          joint knee = hinge lower to:pivot -> bend: angle in 0..1 rest: 0
          animate elbow pingpong period: 2
          animate knee pingpong period: 3
        }"""
        nodes = parse(src)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        compiled = compile_ir(shape, program=nodes)
        self.assertEqual({c.name: c.period for c in compiled.channels},
                         {"elbow": 2, "knee": 3})
        self.assertEqual({j.id for j in compiled.joints}, {"elbow", "knee"})

    def test_smoothstep_field_source_to_ir(self):
        src = """soft = shape {
          part tissue = cube((0.1, 0.1, 0.1))
          part guide = cube((0.05, 0.05, 0.05))
          anchor pivot = axis(segment((0,0,0), (0,0,1)))
          joint elbow = hinge guide to:pivot -> bend: angle in 0..2 rest: 0
          deform tissue with:weights(elbow: smoothstep(ramp(along:(1,0,0), over:0..1)))
        }"""
        nodes = parse(src)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        binding = next(x for x in shape.body if isinstance(x, A.DeformStmt))
        field = lower_binding(binding.weights, {"elbow"})["skin"]["influences"][0]["field"]
        self.assertEqual(field["kind"], "smoothstep")
        self.assertEqual(field["of"]["kind"], "ramp")
        tissue = next(p for p in compile_ir(shape, program=nodes).parts if p.id == "tissue")
        self.assertEqual(tissue.deformation["skin"]["influences"][0]["field"], field)

    def test_invalid_joint_does_not_downgrade_to_rigid_export(self):
        src = """invalid = shape {
          part tissue = cube((0.1, 0.1, 0.1))
          part guide = cube((0.05, 0.05, 0.05))
          anchor pivot = axis(segment((0,0,0), (0,0,1)))
          joint shoulder = hinge guide to:pivot -> theta: angle in 0..1 rest: 0
          deform tissue with:weights(typo: 1)
        }"""
        nodes = parse(src)
        shape = next(x for x in nodes if isinstance(x, A.ShapeDef))
        with self.assertRaisesRegex(ValueError, "unknown joint"):
            compile_ir(shape, program=nodes)


if __name__ == "__main__":
    unittest.main()
