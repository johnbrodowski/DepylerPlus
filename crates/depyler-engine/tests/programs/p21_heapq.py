import heapq
from heapq import heappush, heappop
from dataclasses import dataclass, field


@dataclass(order=True)
class Job:
    priority: int
    name: str = field(compare=False)


queue = []
for p, n in [(5, "e"), (1, "a"), (4, "d"), (2, "b"), (3, "c"), (1, "z")]:
    heappush(queue, Job(p, n))
print([j.name for j in queue])
while queue:
    print(heappop(queue).name, end=" ")
print()

h = [9, 4, 7, 1, 8, 2]
heapq.heapify(h)
print(h)
print(heapq.heappushpop(h, 0), heapq.heappushpop(h, 5), heapq.heapreplace(h, 3), h)
print(heapq.nsmallest(3, h), heapq.nlargest(2, [3, 1, 4, 1, 5]))

pq = []
heapq.heappush(pq, (2, "write"))
heapq.heappush(pq, (1, "plan"))
priority, task = heapq.heappop(pq)
print(priority, task, len(pq))
try:
    heapq.heappop([1][1:])
except IndexError as e:
    print(e)


def dijkstra(graph, start):
    dist = {start: 0}
    q = [(0, start)]
    while q:
        d, node = heapq.heappop(q)
        if d > dist.get(node, 10 ** 9):
            continue
        for nxt, w in graph[node]:
            nd = d + w
            if nd < dist.get(nxt, 10 ** 9):
                dist[nxt] = nd
                heapq.heappush(q, (nd, nxt))
    return dist


print(sorted(dijkstra({"a": [("b", 4), ("c", 1)], "c": [("b", 2)], "b": []}, "a").items()))
