import json
import pathlib
import unittest

from migrate_manifest import migrate

FIXTURES = pathlib.Path(__file__).parent / "fixtures"


def load(name):
    return json.loads((FIXTURES / f"{name}.v1.json").read_text(encoding="utf-8-sig"))


def has_pascal_keys(value):
    if isinstance(value, dict):
        return any(k[:1].isupper() for k in value) or any(has_pascal_keys(v) for v in value.values())
    if isinstance(value, list):
        return any(has_pascal_keys(v) for v in value)
    return False


class MigrateManifestTests(unittest.TestCase):
    def test_native_plugin(self):
        out, _, manual = migrate(load("calculator"))
        self.assertEqual(out["apiVersion"], 2)
        self.assertEqual(out["runtime"], "native")
        self.assertEqual(out["lifetime"], "call")
        self.assertEqual(out["executable"], "Calculator.exe")
        self.assertEqual(out["commands"][0], {"id": "copy", "title": "Calculator help / 计算器用法", "context": False})
        self.assertEqual(out["settings"][0]["key"], "digits")
        self.assertFalse(has_pascal_keys(out))
        self.assertTrue(any("wire protocol" in m for m in manual))

    def test_context_permissions_preserved(self):
        out, _, _ = migrate(load("pathtools"))
        self.assertEqual(out["permissions"], ["context.read", "clipboard.write", "files.open"])
        self.assertTrue(out["commands"][1]["context"])

    def test_shared_dotnet_becomes_native_exe(self):
        out, _, manual = migrate(load("lantransfer"))
        self.assertEqual(out["runtime"], "native")
        self.assertEqual(out["executable"], "LanTransfer.exe")
        self.assertNotIn("dotNetMajor", out)
        self.assertTrue(out["hasWindow"])
        self.assertTrue(out["supportsHotkey"])
        self.assertTrue(any("SharedDotNet is removed" in m for m in manual))

    def test_webpage_only_manifest_changes(self):
        out, _, manual = migrate(load("categorydesk"))
        self.assertEqual(out["runtime"], "webPage")
        self.assertEqual(out["pages"], [{"id": "desk", "name": "工作台", "entry": "index.html"}])
        self.assertEqual(out["permissions"], ["category.files.read"])
        self.assertNotIn("lifetime", out)
        self.assertEqual(manual, [])

    def test_appearance_neumorphic(self):
        out, _, manual = migrate(load("neumorphicicons"))
        self.assertEqual(out["runtime"], "appearance")
        self.assertEqual(out["iconStyles"][0], {"id": "neumorphic", "name": "新拟态", "renderer": "neumorphic"})
        self.assertEqual(manual, [])

    def test_declarative_effect_keys_camel_case_values_kept(self):
        out, _, manual = migrate(load("creativeiconeffects"))
        style = out["iconStyles"][0]
        self.assertEqual(style["renderer"], "declarative")
        effect = style["effect"]
        self.assertEqual(effect["version"], 1)
        self.assertEqual(effect["layers"][0]["kind"], "Shadow")
        self.assertEqual(effect["layers"][0]["color"], "$accent")
        self.assertFalse(has_pascal_keys(out))
        self.assertEqual(manual, [])

    def test_v2_input_is_unchanged(self):
        v2, _, _ = migrate(load("calculator"))
        again, notes, manual = migrate(v2)
        self.assertEqual(again, v2)
        self.assertIn("already API v2", notes[0])
        self.assertEqual(manual, [])


if __name__ == "__main__":
    unittest.main()
