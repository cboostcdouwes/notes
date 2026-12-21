"""Tests: `python3 -m unittest discover -s tests` from the architecture-map folder.

The analysis tests run the whole pipeline on tests/fixture, a small workspace whose model.toml and
design.md break each rule once; indexing it needs rust-analyzer, as build.py does.
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))

from archmap import analysis, code, docs, export, model, rustsrc, scip, workspace  # noqa: E402

FIXTURE = HERE / "fixture"


# --- Pieces ---------------------------------------------------------------------------------------


class ScipSymbols(unittest.TestCase):
    def test_symbol_round_trips_through_parse_and_format(self):
        for text in [
            "rust-analyzer cargo alpha 0.0.0 api/Api#run().",
            "rust-analyzer cargo alpha 0.0.0 api/Settings#speed.",
            "rust-analyzer cargo alpha 0.0.0 impl#[`B<T>`][Api]run().",
            "rust-analyzer cargo std https://github.com/rust-lang/rust/library/std vec/Vec#",
        ]:
            self.assertEqual(code._format_symbol(scip.parse_symbol(text)), text)

    def test_method_descriptor_is_a_method(self):
        symbol = scip.parse_symbol("rust-analyzer cargo alpha 0.0.0 api/Api#run().")
        self.assertEqual([d.suffix for d in symbol.descriptors], ["namespace", "type", "method"])

    def test_local_symbol_is_local(self):
        self.assertTrue(scip.parse_symbol("local 7").is_local)


class RustSource(unittest.TestCase):
    def test_mask_keeps_positions_and_blanks_comments_and_strings(self):
        text = 'let a = "x { y"; // z }\nfn f() {}'
        masked = rustsrc.mask(text)
        self.assertEqual(len(masked), len(text))
        self.assertEqual(masked.count("{"), text.count("{") - 1)
        self.assertNotIn("z", masked)
        self.assertEqual(masked.index("fn"), text.index("fn"))

    def test_split_top_ignores_commas_inside_brackets_and_generics(self):
        text = "a: Vec<(u8, u16)>, b: [u8; 2], c: fn(u8, u8)"
        parts = [text[s:e].strip() for s, e in rustsrc.split_top(text, 0, len(text))]
        self.assertEqual(parts, ["a: Vec<(u8, u16)>", "b: [u8; 2]", "c: fn(u8, u8)"])

    def test_impl_block_records_its_for(self):
        masked = rustsrc.mask("impl<T> Api for B<T> { fn run(&self) {} }")
        blocks = rustsrc.impl_blocks(masked)
        self.assertEqual(len(blocks), 1)
        self.assertIsNotNone(blocks[0].for_at)


class DesignDocument(unittest.TestCase):
    def setUp(self):
        self.document = docs.parse("design", FIXTURE / "design.md")

    def test_settled_names_come_from_the_comment(self):
        settled = {name for block in self.document.blocks for name in block.settled}
        self.assertEqual(settled, {"Api", "Settings", "Missing"})

    def test_rust_block_items_are_found_with_their_members(self):
        by_name = {item.name: item for item in self.document.items}
        self.assertEqual(by_name["Api"].kind, "trait")
        self.assertEqual({m.name for m in by_name["Api"].members}, {"run", "stop"})
        self.assertEqual({m.name for m in by_name["Settings"].members}, {"speed"})

    def test_a_todo_heading_is_a_todo_section(self):
        self.assertTrue(docs.find_section({"design": self.document}, "design#section about gamma").todo)


class ModelFile(unittest.TestCase):
    def load(self, text: str) -> model.Model:
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "model.toml"
            (Path(directory) / "Cargo.toml").write_text("[workspace]\n")
            path.write_text(text)
            return model.load(path)

    def problems(self, text: str) -> list[str]:
        with self.assertRaises(model.ModelError) as caught:
            self.load(text)
        return caught.exception.problems

    def test_unknown_key_is_a_problem(self):
        problems = self.problems('[[node]]\nid = "a"\ncolour = "red"\n')
        self.assertTrue(any("colour" in p for p in problems))

    def test_unknown_parent_is_a_problem(self):
        problems = self.problems('[[node]]\nid = "a"\nparent = "nowhere"\n')
        self.assertTrue(any("nowhere" in p for p in problems))

    def test_parent_loop_is_a_problem(self):
        problems = self.problems('[[node]]\nid = "a"\nparent = "b"\n[[node]]\nid = "b"\nparent = "a"\n')
        self.assertTrue(any("loop" in p for p in problems))

    def test_unknown_role_is_a_problem(self):
        problems = self.problems('[[node]]\nid = "a"\nrole = "boss"\n')
        self.assertTrue(any("boss" in p for p in problems))

    def test_interface_owner_must_be_a_node(self):
        problems = self.problems('[[interface]]\nid = "i"\nowner = "nobody"\n')
        self.assertTrue(any("nobody" in p for p in problems))

    def test_part_is_a_boundary_and_component_is_not(self):
        loaded = self.load('[[node]]\nid = "p"\n[[node]]\nid = "c"\nkind = "component"\nparent = "p"\n')
        self.assertEqual(loaded.boundary_of("c"), "p")


class Baseline(unittest.TestCase):
    def test_changes_between_snapshots(self):
        before = {"i": {"x": "fn x()", "y": "fn y()"}}
        after = {"i": {"x": "fn x(a: u8)", "z": "fn z()"}}
        changes = {(c["id"], c["change"]) for c in export.compare_snapshots(before, after)}
        self.assertEqual(changes, {("x", "changed"), ("y", "removed"), ("z", "added")})


# --- The analysis, on the fixture workspace -------------------------------------------------------


def setUpModule():
    global FIXTURE_MODEL, GRAPH, CRATES, DOCUMENTS, RESULT, TARGET
    FIXTURE_MODEL = model.load(FIXTURE / "model.toml")
    root = FIXTURE_MODEL.workspace
    TARGET = tempfile.TemporaryDirectory()
    try:
        data, _ = workspace.scip_index(root, Path(TARGET.name) / "index.scip", Path(TARGET.name) / "target")
    except workspace.ToolError as error:
        raise unittest.SkipTest(f"cannot index the fixture: {error}")
    CRATES = workspace.metadata(root)
    GRAPH = code.build(root, scip.read_index(data), {c.name: c.directory for c in CRATES})
    DOCUMENTS = {key: docs.parse(key, path) for key, path in FIXTURE_MODEL.documents.items()}
    RESULT = analysis.analyse(FIXTURE_MODEL, GRAPH, CRATES, DOCUMENTS, [])


def tearDownModule():
    TARGET.cleanup()


def findings(rule: str) -> list[analysis.Finding]:
    return [f for f in RESULT.findings if f.rule == rule]


def about(rule: str, *subjects: str) -> list[analysis.Finding]:
    """The findings of `rule` whose subjects include all of `subjects`."""
    return [f for f in findings(rule) if all(s in f.subjects for s in subjects)]


class Rules(unittest.TestCase):
    def test_model_reports_a_doc_reference_to_no_heading(self):
        self.assertTrue(about("model", "c"))

    def test_unclaimed_crate_reports_a_crate_no_node_claims(self):
        self.assertTrue(any("omega" in f.message for f in findings("unclaimed-crate")))

    def test_selector_empty_reports_a_selector_without_items(self):
        self.assertTrue(about("selector-empty", "if:a-empty"))

    def test_interface_overlap_reports_an_item_two_interfaces_select(self):
        self.assertTrue(about("interface-overlap", "code:alpha::Twice", "if:a-twice-1", "if:a-twice-2"))

    def test_interface_foreign_reports_an_item_of_another_part(self):
        self.assertTrue(about("interface-foreign", "if:b-foreign", "code:alpha::foreign_one()"))

    def test_forbidden_dependency_reports_code_use(self):
        self.assertTrue([f for f in about("forbidden-dependency", "c", "a") if f.evidence and "line" in f.evidence[0] and f.evidence[0].get("source")])

    def test_forbidden_dependency_reports_the_cargo_dependency(self):
        self.assertTrue([f for f in about("forbidden-dependency", "c", "a") if f.evidence[0]["file"].endswith("Cargo.toml")])

    def test_undeclared_use_reports_an_item_outside_every_interface(self):
        self.assertTrue(about("undeclared-use", "b", "a", "code:alpha::helper()"))

    def test_use_through_an_interface_is_counted_not_reported(self):
        self.assertIn(("b", "a-api"), RESULT.uses)
        self.assertFalse(about("undeclared-use", "code:alpha::api::Api"))

    def test_interface_leak_reports_a_type_in_no_interface(self):
        self.assertTrue(about("interface-leak", "if:a-api", "code:alpha::Inner"))

    def test_settled_missing_reports_a_settled_name_without_code(self):
        self.assertTrue([f for f in findings("settled-missing") if "`Missing`" in f.message])

    def test_doc_missing_reports_a_designed_member_without_code(self):
        self.assertTrue(about("doc-missing", "code:alpha::api::Api"))

    def test_doc_differs_reports_a_different_signature(self):
        self.assertTrue(about("doc-differs", "code:alpha::api::make()"))

    def test_doc_incomplete_reports_a_field_the_design_lacks(self):
        self.assertTrue(about("doc-incomplete", "code:alpha::api::Settings::extra"))

    def test_undesigned_reports_an_interface_item_no_block_defines(self):
        self.assertTrue(about("undesigned", "code:alpha::api::Mode"))

    def test_no_design_reports_an_interface_whose_section_is_a_todo(self):
        self.assertTrue(about("no-design", "if:c-api"))

    def test_public_unused_reports_a_public_item_nobody_uses(self):
        self.assertTrue(about("public-unused", "a", "code:alpha::unused()"))

    def test_cycle_reports_parts_that_use_each_other(self):
        self.assertTrue(about("cycle", "dx", "dy"))

    def test_stale_index_reports_a_file_changed_after_indexing(self):
        stale = analysis.analyse(FIXTURE_MODEL, GRAPH, CRATES, DOCUMENTS, ["crates/alpha/src/lib.rs"])
        self.assertTrue([f for f in stale.findings if f.rule == "stale-index" and f.evidence[0]["file"] == "crates/alpha/src/lib.rs"])

    def test_every_rule_has_a_case_in_the_fixture(self):
        found = {f.rule for f in RESULT.findings} | {"stale-index"}
        self.assertEqual(set(analysis.RULES) - found, set())


if __name__ == "__main__":
    unittest.main()
