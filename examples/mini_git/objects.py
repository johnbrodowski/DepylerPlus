"""Core Git-like data objects: built-in subclasses, namedtuples, and exceptions."""

from collections import namedtuple


class RepoError(Exception):
    pass


class MergeConflictError(RepoError):
    pass


class Oid(str):
    def short(self):
        return self[:8]


class CommitMeta(dict):
    def summary_line(self):
        author = self.get("author", "unknown")
        branch = self.get("branch", "main")
        return "[{branch}] by {author}".format(branch=branch, author=author)


TreeEntry = namedtuple("TreeEntry", "path oid")
Commit = namedtuple("Commit", "oid parents message tree meta")


def deterministic_hash(text):
    """FNV-1a 64-bit style hex hash (deterministic across Python and Rust)."""
    h = 2166136261
    for ch in text:
        h = ((h ^ ord(ch)) * 16777619) & 0xFFFFFFFF
    return Oid("{:08x}{:08x}".format(h, (h ^ 0xA5A55A5A) & 0xFFFFFFFF))
