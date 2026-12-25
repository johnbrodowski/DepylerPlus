"""High-level Repository API combining ObjectStore, Diff/Merge, and Graph."""

import diff_engine as de
import graph_walk as gw
from graph import ObjectStore
from objects import RepoError


class Repository:
    def __init__(self, name, author="dev"):
        self.store = ObjectStore(name)
        self.author = author
        self.head_branch = "main"
        self.refs = {}
        self.workdir = {}
        self.staged = {}

    def tree_to_dict(self, commit):
        out = {}
        for entry in commit.tree:
            path, oid = entry
            out[path] = oid
        return out

    def write_file(self, path, content):
        self.workdir[path] = content

    def add(self, path):
        if path not in self.workdir:
            raise RepoError("File not in workdir: {}".format(path))
        oid = self.store.put_blob(self.workdir[path])
        self.staged[path] = oid

    def add_all(self):
        for path in sorted(self.workdir.keys()):
            self.add(path)

    def current_oid(self):
        return self.refs.get(self.head_branch, None)

    def commit(self, message):
        cur = self.current_oid()
        parents = [cur] if cur is not None else []
        tree = self.tree_to_dict(self.store.get_commit(cur)) if cur is not None else {}
        for path, oid in self.staged.items():
            tree[path] = oid
        c = self.store.put_commit(parents, message, tree, self.author, self.head_branch)
        self.refs[self.head_branch] = c.oid
        self.staged = {}
        return c

    def create_branch(self, name):
        cur = self.current_oid()
        if cur is None:
            raise RepoError("Cannot branch before initial commit")
        if name in self.refs:
            raise RepoError("Branch '{}' already exists".format(name))
        self.refs[name] = cur

    def checkout(self, branch):
        if branch not in self.refs:
            raise RepoError("Unknown branch '{}'".format(branch))
        self.head_branch = branch
        c = self.store.get_commit(self.refs[branch])
        self.workdir = {}
        for entry in c.tree:
            path, oid = entry
            self.workdir[path] = self.store.get_blob(oid)
        self.staged = {}

    def diff_workdir(self, path):
        cur = self.current_oid()
        old_text = ""
        if cur is not None:
            tree = self.tree_to_dict(self.store.get_commit(cur))
            if path in tree:
                old_text = self.store.get_blob(tree[path])
        new_text = self.workdir.get(path, "")
        return de.format_diff(path, old_text, new_text)

    def merge(self, other_branch):
        if other_branch not in self.refs:
            raise RepoError("Unknown branch '{}'".format(other_branch))
        ours_oid = self.current_oid()
        theirs_oid = self.refs[other_branch]
        base_oid = gw.find_merge_base(self.store, ours_oid, theirs_oid)

        base_tree = self.tree_to_dict(self.store.get_commit(base_oid)) if base_oid is not None else {}
        ours_tree = self.tree_to_dict(self.store.get_commit(ours_oid))
        theirs_tree = self.tree_to_dict(self.store.get_commit(theirs_oid))

        all_paths = sorted(list(set(base_tree.keys()) | set(ours_tree.keys()) | set(theirs_tree.keys())))
        merged_tree = {}
        for p in all_paths:
            b_txt = self.store.get_blob(base_tree[p]) if p in base_tree else ""
            o_txt = self.store.get_blob(ours_tree[p]) if p in ours_tree else ""
            t_txt = self.store.get_blob(theirs_tree[p]) if p in theirs_tree else ""
            merged_txt = de.three_way_merge(p, b_txt, o_txt, t_txt)
            self.workdir[p] = merged_txt
            merged_tree[p] = self.store.put_blob(merged_txt)

        msg = "Merge branch '{}' into '{}'".format(other_branch, self.head_branch)
        c = self.store.put_commit([ours_oid, theirs_oid], msg, merged_tree, self.author, self.head_branch)
        self.refs[self.head_branch] = c.oid
        self.staged = {}
        return c

    def log_lines(self):
        cur = self.current_oid()
        if cur is None:
            return []
        history = gw.walk_history(self.store, cur)
        lines = []
        for c in history:
            lines.append("{oid} {meta} - {msg}".format(oid=c.oid.short(), meta=c.meta.summary_line(), msg=c.message))
        return lines
