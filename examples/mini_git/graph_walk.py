"""Commit graph traversal (BFS merge-base finder and history walk)."""

from collections import deque


def ancestors_with_dist(store, start_oid):
    dist = {str(start_oid): 0}
    q = deque([str(start_oid)])
    while q:
        cur = q.popleft()
        d = dist[cur]
        commit = store.get_commit(cur)
        for p in commit.parents:
            ps = str(p)
            if ps not in dist:
                dist[ps] = d + 1
                q.append(ps)
    return dist


def find_merge_base(store, oid_a, oid_b):
    anc_a = ancestors_with_dist(store, oid_a)
    anc_b = ancestors_with_dist(store, oid_b)
    best_oid = None
    best_score = 999999
    for cid in sorted(anc_a.keys()):
        if cid in anc_b:
            score = anc_a[cid] + anc_b[cid]
            if score < best_score:
                best_score = score
                best_oid = cid
    return best_oid


def walk_history(store, start_oid):
    seen = set()
    q = deque([str(start_oid)])
    order = []
    while q:
        cur = q.popleft()
        if cur in seen:
            continue
        seen.add(cur)
        c = store.get_commit(cur)
        order.append(c)
        for p in c.parents:
            ps = str(p)
            if ps not in seen:
                q.append(ps)
    return order
