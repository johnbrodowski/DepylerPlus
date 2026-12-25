"""Content-addressed object store with JSON persistence on disk."""

import json
import os
import tempfile
from objects import Commit, CommitMeta, Oid, RepoError, TreeEntry, deterministic_hash


class ObjectStore:
    def __init__(self, repo_name):
        self.repo_dir = os.path.join(tempfile.gettempdir(), "mini_git_" + repo_name)
        os.makedirs(self.repo_dir, exist_ok=True)
        self.blobs = {}
        self.commits = {}

    def put_blob(self, content):
        oid = deterministic_hash("blob:" + content)
        self.blobs[str(oid)] = content
        return oid

    def get_blob(self, oid):
        key = str(oid)
        if key not in self.blobs:
            raise RepoError("Missing blob {}".format(key))
        return self.blobs[key]

    def put_commit(self, parents, message, tree_map, author, branch):
        entries = []
        for path in sorted(tree_map.keys()):
            entries.append(TreeEntry(path, tree_map[path]))
        payload = message + "|" + ",".join([str(p) for p in parents]) + "|" + ",".join([f"{e.path}={e.oid}" for e in entries])
        oid = deterministic_hash("commit:" + payload)
        meta = CommitMeta()
        meta["author"] = author
        meta["branch"] = branch
        commit = Commit(oid, list(parents), message, entries, meta)
        self.commits[str(oid)] = commit
        return commit

    def get_commit(self, oid):
        key = str(oid)
        if key not in self.commits:
            raise RepoError("Missing commit {}".format(key))
        return self.commits[key]

    def save_snapshot(self, filename, refs, head_branch):
        path = os.path.join(self.repo_dir, filename)
        commit_dump = {}
        for cid in sorted(self.commits.keys()):
            c = self.commits[cid]
            commit_dump[cid] = {
                "message": c.message,
                "parents": [str(p) for p in c.parents],
                "tree": [[e.path, str(e.oid)] for e in c.tree],
                "author": c.meta.get("author", ""),
                "branch": c.meta.get("branch", ""),
            }
        data = {
            "head": head_branch,
            "refs": {k: str(v) for k, v in refs.items()},
            "blobs": self.blobs,
            "commits": commit_dump,
        }
        with open(path, "w") as f:
            f.write(json.dumps(data, sort_keys=True))
        return path

    def load_snapshot_summary(self, path):
        with open(path, "r") as f:
            data = json.loads(f.read())
        os.remove(path)
        return (data["head"], len(data["blobs"]), len(data["commits"]), sorted(data["refs"].keys()))
