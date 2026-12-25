"""LCS line-by-line diff engine and 3-way merge with conflict detection."""

from objects import MergeConflictError


def lcs_diff(old_lines, new_lines):
    m = len(old_lines)
    n = len(new_lines)
    dp = [[0] * (n + 1) for _ in range(m + 1)]
    for i in range(m - 1, -1, -1):
        for j in range(n - 1, -1, -1):
            if old_lines[i] == new_lines[j]:
                dp[i][j] = dp[i + 1][j + 1] + 1
            else:
                dp[i][j] = dp[i + 1][j] if dp[i + 1][j] >= dp[i][j + 1] else dp[i][j + 1]

    ops = []
    i = 0
    j = 0
    while i < m and j < n:
        if old_lines[i] == new_lines[j]:
            ops.append((" ", old_lines[i]))
            i += 1
            j += 1
        elif dp[i + 1][j] >= dp[i][j + 1]:
            ops.append(("-", old_lines[i]))
            i += 1
        else:
            ops.append(("+", new_lines[j]))
            j += 1
    while i < m:
        ops.append(("-", old_lines[i]))
        i += 1
    while j < n:
        ops.append(("+", new_lines[j]))
        j += 1
    return ops


def format_diff(path, old_text, new_text):
    old_lines = old_text.splitlines()
    new_lines = new_text.splitlines()
    ops = lcs_diff(old_lines, new_lines)
    out = ["--- a/{}".format(path), "+++ b/{}".format(path)]
    for tag, line in ops:
        out.append("{}{}".format(tag, line))
    return "\n".join(out)


def three_way_merge(path, base_text, ours_text, theirs_text):
    if ours_text == theirs_text:
        return ours_text
    if ours_text == base_text:
        return theirs_text
    if theirs_text == base_text:
        return ours_text

    base_lines = base_text.splitlines()
    ours_lines = ours_text.splitlines()
    theirs_lines = theirs_text.splitlines()

    max_len = max(len(base_lines), len(ours_lines), len(theirs_lines))
    merged = []
    for i in range(max_len):
        b = base_lines[i] if i < len(base_lines) else None
        o = ours_lines[i] if i < len(ours_lines) else None
        t = theirs_lines[i] if i < len(theirs_lines) else None
        if o == t:
            if o is not None:
                merged.append(o)
        elif o == b:
            if t is not None:
                merged.append(t)
        elif t == b:
            if o is not None:
                merged.append(o)
        else:
            raise MergeConflictError("Conflict in {} at line {}: '{}' vs '{}'".format(path, i + 1, o, t))
    return "\n".join(merged)
