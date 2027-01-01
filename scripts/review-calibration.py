"""Read the review example's CSV on stdin and print Rust calibration rows."""
import csv
import json
import math
import statistics
import sys

ratings = {b['strategy']: b['ratings']['rage:ffa']['display']
           for b in json.load(open('bots.json'))['bots'] if 'ratings' in b}
rows = list(csv.reader(sys.stdin))
assert len(rows) == 56 * sum(range(2, 9))
for n in range(2, 9):
    train, test = [], []
    for players, seed, bot, loss, decisions in rows:
        if int(players) == n and int(decisions) >= 25:
            group = train if int(seed) < 42 else test
            group.append((float(loss), ratings[bot]))
    train.sort()
    # Each bin has the same number of observations as one strategy.
    size = len(train) // 7
    bins = [train[i * size:(i + 1) * size if i < 6 else None] for i in range(7)]
    anchors = [(round(statistics.mean(x for x, _ in b), 4), round(statistics.mean(y for _, y in b))) for b in bins]
    # Pool adjacent inversions so extra loss can never increase the estimate.
    groups = [[y] for _, y in anchors]
    i = 0
    while i + 1 < len(groups):
        if statistics.mean(groups[i]) < statistics.mean(groups[i + 1]):
            groups[i].extend(groups.pop(i + 1))
            i = max(0, i - 1)
        else:
            i += 1
    levels = [round(statistics.mean(g)) for g in groups for _ in g]
    anchors = [(x, y) for (x, _), y in zip(anchors, levels)]

    def predict(x):
        if x <= anchors[0][0]:
            return anchors[0][1]
        for (a, b), (c, d) in zip(anchors, anchors[1:]):
            if x <= c:
                return b + (d - b) * (x - a) / (c - a)
        return anchors[-1][1]

    errors = sorted(abs(y - predict(x)) for x, y in test)
    radius = math.ceil(errors[math.ceil(len(errors) * .9) - 1])
    print(f'({anchors}, {radius}),')
