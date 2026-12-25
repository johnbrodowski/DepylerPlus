"""Entry point & embedded unittest suite for the 6-file MiniGit VCS."""

import unittest
from objects import MergeConflictError, Oid, CommitMeta
from repo import Repository


class MiniGitTests(unittest.TestCase):
    def test_branch_and_clean_three_way_merge(self):
        r = Repository("clean_merge", author="alice")
        r.write_file("README.md", "Line 1\nLine 2\nLine 3")
        r.write_file("config.ini", "mode=dev\nport=8080")
        r.add_all()
        c0 = r.commit("Initial commit")
        self.assertTrue(isinstance(c0.oid, str))
        self.assertTrue(isinstance(c0.oid, Oid))
        self.assertTrue(isinstance(c0.meta, dict))
        self.assertTrue(isinstance(c0.meta, CommitMeta))

        # Branch feature: edit Line 3 & add new file
        r.create_branch("feature")
        r.checkout("feature")
        r.write_file("README.md", "Line 1\nLine 2\nLine 3 (feature)")
        r.write_file("feature.py", "def run():\n    return 42")
        r.add_all()
        r.commit("Add feature module")

        # Main branch: edit Line 1 independently
        r.checkout("main")
        r.write_file("README.md", "Line 1 (main)\nLine 2\nLine 3")
        r.add("README.md")
        r.commit("Update header on main")

        # Clean 3-way merge should combine both edits automatically!
        mc = r.merge("feature")
        self.assertEqual(len(mc.parents), 2)
        self.assertEqual(r.workdir["README.md"], "Line 1 (main)\nLine 2\nLine 3 (feature)")
        self.assertEqual(r.workdir["feature.py"], "def run():\n    return 42")

        # Disk persistence round-trip
        snap = r.store.save_snapshot("snap.json", r.refs, r.head_branch)
        head, nblobs, ncommits, branches = r.store.load_snapshot_summary(snap)
        self.assertEqual(head, "main")
        self.assertEqual(ncommits, 4)
        self.assertEqual(branches, ["feature", "main"])

    def test_merge_conflict_detected(self):
        r = Repository("conflict_test", author="bob")
        r.write_file("app.txt", "alpha\nbeta\ngamma")
        r.add("app.txt")
        r.commit("Base")

        r.create_branch("side")
        r.checkout("side")
        r.write_file("app.txt", "alpha\nBETA_SIDE\ngamma")
        r.add("app.txt")
        r.commit("Side edit")

        r.checkout("main")
        r.write_file("app.txt", "alpha\nBETA_MAIN\ngamma")
        r.add("app.txt")
        r.commit("Main edit")

        with self.assertRaises(MergeConflictError):
            r.merge("side")


def demo():
    r = Repository("demo_vcs", author="john")
    r.write_file("app.py", "def greet():\n    return 'hello'\n")
    r.add("app.py")
    r.commit("Initial app")

    r.create_branch("v2")
    r.checkout("v2")
    r.write_file("app.py", "def greet():\n    return 'hello world'\n")
    r.write_file("util.py", "VERSION = 2\n")
    r.add_all()
    r.commit("Bump to v2")

    r.checkout("main")
    r.write_file("notes.txt", "release checklist\n")
    r.add("notes.txt")
    r.commit("Add release notes")

    r.merge("v2")
    print("=== MINI-GIT LOG ===")
    for line in r.log_lines():
        print(" ", line)
    r.write_file("util.py", "VERSION = 3\nDEBUG = False\n")
    print("=== WORKDIR DIFF ===")
    print(r.diff_workdir("util.py"))


if __name__ == "__main__":
    demo()
    unittest.main()
