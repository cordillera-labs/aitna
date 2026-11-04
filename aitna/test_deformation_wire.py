"""Optional deformation IR-wire roundtrip, without a Blender installation."""

import unittest

from aitna.ir import AssetIR, PartNode, asset_from_json, asset_to_json


def deformation():
    return {
        "skin": {
            "influences": [
                {"joint": "upper", "field": {"kind": "complement", "of": {
                    "kind": "ramp", "axis": [0.0, 0.0, 1.0],
                    "start": 0.25, "end": 0.75}}},
                {"joint": "elbow", "field": {
                    "kind": "ramp", "axis": [0.0, 0.0, 1.0],
                    "start": 0.25, "end": 0.75}},
            ],
        },
        "correctives": [{
            "name": "elbow_bulge",
            "displacement": {"vector": [0.0, 0.02, 0.0],
                             "mask": {"kind": "constant", "value": 1.0}},
            "driver": {"factors": [{"joint": "elbow", "start": 0.0, "end": 1.5}]},
        }],
    }


class DeformationWireTests(unittest.TestCase):
    def test_existing_parts_still_omit_deformation_key(self):
        ir = AssetIR(shape="a", parts=[PartNode("flesh")])
        row = asset_to_json(ir)["parts"][0]
        self.assertNotIn("deformation", row)

    def test_explicit_binding_is_lossless_on_python_wire(self):
        d = deformation()
        ir = AssetIR(shape="a", parts=[PartNode("flesh", deformation=d)])
        encoded = asset_to_json(ir)
        self.assertEqual(encoded["parts"][0]["deformation"], d)
        read = asset_from_json(encoded)
        self.assertEqual(read.parts[0].deformation, d)
        self.assertEqual(asset_to_json(read), encoded)


if __name__ == "__main__":
    unittest.main()
