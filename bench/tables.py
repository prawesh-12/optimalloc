#!/usr/bin/env python3
"""Generates BENCHMARKS.md, the chart and the table in the README from the measurements in bench/results."""
import math
import os
import re
import statistics
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
RESULTS = os.environ.get("OUT", f"{HERE}/results")
OURS = "optimalloc"
OTHERS = ["mailloc", "mimalloc", "jemalloc", "snmalloc", "rpmalloc", "glibc"]
SUITES = [("rust-programs", "Rust programs"), ("c-programs", "C and C++ programs"), ("small-tests", "Small tests")]
LEVEL = 0.02
HEAD = """# Benchmark results

See [how the benchmarks work](bench/README.md).

## How to read the tables

- **Speed:** a higher number is better. The row says so when a lower number is better.
- **Memory:** a lower number is better.
- **The last column** compares optimalloc with the best other allocator. 1.10 means 10% better. 0.90 means 10% worse.
- **cold** is the first run in a new process.
- **p99** is the time that 99 of 100 requests stay below.

Each part ran on one machine. Compare the allocators within one part. Do not compare one part with another part.

The script `bench/tables.py` writes this page from [the measurements](bench/results).
"""
CHART = """![Average speed and memory of optimalloc against six other allocators](bench/results/overview.svg)

Bars to the right of the line mean that optimalloc is better.

"""


class Suite:
    """The median of all rounds: `speed[row][allocator]` and `memory[workload][allocator]`."""

    def __init__(self, path):
        speed, memory = defaultdict(lambda: defaultdict(list)), defaultdict(lambda: defaultdict(list))
        self.unit, self.lower, self.failed = {}, {}, defaultdict(int)
        rounds = set()
        for line in open(path):
            f = line.rstrip("\n").split("\t")
            if f[0] == "test":
                continue
            if path.endswith("c-programs.tsv"):
                row, name, value, peak, turn = f[0], f[1].replace("sys", "glibc"), float(f[3]), int(f[7]) / 1024, f[2]
                unit, lower, workload = "s", True, f[0]
            else:
                name, workload, metric, turn = f[0].replace("system", "glibc"), f[1], f[2], f[6]
                if metric == "failed":
                    self.failed[name, workload] += 1
                    continue
                row = workload if metric in ("warm", "value") else f"{workload}, {metric}"
                value, unit, peak, lower = float(f[3]), f[4], float(f[5]), f[7] == "lower" or f[4] in ("MiB", "ns", "us")
            rounds.add(turn)
            speed[row][name].append(value)
            memory[workload][name].append(peak)
            self.unit[row], self.lower[row] = unit, lower
        self.rounds = len(rounds)
        middle = lambda table: {row: {name: statistics.median(v) for name, v in all.items()} for row, all in table.items()}
        # An interrupted run can leave rows without optimalloc or without the others.
        whole = lambda table: {row: all for row, all in table.items() if OURS in all and len(all) > 1}
        self.speed, self.memory = whole(middle(speed)), whole(middle(memory))

    def ratios(self, what, name):
        """How many times better optimalloc is, for each row."""
        table = getattr(self, what)
        out = {}
        for row, all in table.items():
            if name in all and OURS in all:
                ours, theirs = max(all[OURS], 1e-9), max(all[name], 1e-9)
                out[row] = theirs / ours if what == "memory" or self.lower[row] else ours / theirs
        return out

    def best(self, what):
        """For each row, the best other allocator, and how optimalloc compares with it."""
        out = {}
        for name in OTHERS:
            for row, ratio in self.ratios(what, name).items():
                if row not in out or ratio < out[row][0]:
                    out[row] = (ratio, name)
        return out


def average(ratios):
    """The geometric mean, or None if there are no rows."""
    return math.exp(statistics.mean(math.log(r) for r in ratios.values())) if ratios else None


def words(ratio, better, worse):
    if ratio is None:
        return "-"
    if abs(ratio - 1) <= LEVEL:
        return "level"
    if better == "faster":
        return f"{ratio:.1f}x as fast" if ratio >= 1.5 else f"{(ratio - 1) * 100:.0f}% faster" if ratio > 1 else f"{(1 / ratio - 1) * 100:.0f}% slower"
    return f"{(1 - 1 / ratio) * 100:.0f}% less" if ratio > 1 else f"{(1 / ratio - 1) * 100:.0f}% more"


def table(head, rows):
    return "\n".join(["| " + " | ".join(head) + " |", "| --- |" + " ---: |" * (len(head) - 1)] + ["| " + " | ".join(r) + " |" for r in rows])


def overview(suites):
    rows = []
    for name in OTHERS:
        rows.append([name] + [words(average(s.ratios(what, name)), *pair)
                              for what, pair in (("speed", ("faster", "slower")), ("memory", ("less", "more"))) for _, s in suites])
    return table(["optimalloc against"] + [f"{t}, speed" for t, _ in suites] + [f"{t}, memory" for t, _ in suites], rows)


def summary(suites):
    """The table in the README, without the small tests."""
    suites = [(title, suite) for title, suite in suites if title != "Small tests"]
    pairs = (("speed", ("faster", "slower")), ("memory", ("less", "more")))
    rows = [[name] + [words(average(s.ratios(what, name)), *pair) for _, s in suites for what, pair in pairs] for name in OTHERS]
    return table(["optimalloc against"] + [f"{t}: {what}" for t, _ in suites for what, _ in pairs], rows)


def counts(suite, what):
    all = [r for r, _ in suite.best(what).values()]
    return [str(sum(r > 1 + LEVEL for r in all)), str(sum(abs(r - 1) <= LEVEL for r in all)), str(sum(r < 1 - LEVEL for r in all))]


def number(value):
    return f"{value:.4g}" if value < 1e4 else f"{value:,.0f}"


def full(suite, what):
    rows, best = [], suite.best(what)
    for row, all in getattr(suite, what).items():
        ratio, name = best[row]
        unit = "" if what == "memory" else f" ({suite.unit[row]}{', lower is better' if suite.lower[row] else ''})"
        cells = [f"**{number(all[OURS])}**"] + [number(all[n]) if n in all else "-" for n in OTHERS]
        rows.append([row + unit] + cells + [f"{ratio:.2f} {name}"])
    return table(["", OURS] + OTHERS + ["against the best"], rows)


def chart(suites):
    """An SVG with speed and memory against each other allocator. Bars to the right mean that optimalloc is better."""
    row, left, width, gap = 22, 104, 250, 50
    low, high = math.log(0.6), math.log(2.8)
    place = lambda ratio: (math.log(min(max(ratio, 0.6), 2.8)) - low) / (high - low) * width
    out, y = [], 26
    for column, title in enumerate(("Speed", "Memory")):
        out.append(f'<text class="b" x="{left + column * (width + gap)}" y="16">{title}</text>')
    for title, suite in suites:
        y += 20
        out.append(f'<text class="b" x="0" y="{y}">{title}</text>')
        for name in OTHERS:
            y += row
            out.append(f'<text x="0" y="{y}">{name}</text>')
            for column, what in enumerate(("speed", "memory")):
                x = left + column * (width + gap)
                ratio = average(suite.ratios(what, name))
                if ratio is None:
                    continue
                a, b = sorted((place(1), place(ratio)))
                kind = "n" if abs(ratio - 1) <= LEVEL else "g" if ratio > 1 else "r"
                out.append(f'<rect class="{kind}" x="{x + a:.1f}" y="{y - 11}" width="{max(b - a, 1.5):.1f}" height="13" rx="2"/>')
                out.append(f'<path class="l" d="M{x + place(1):.1f} {y - 16}v22"/>')
                at, anchor = (x + b + 5, "start") if ratio >= 1 else (x + a - 5, "end")
                out.append(f'<text x="{at:.1f}" y="{y}" text-anchor="{anchor}">{ratio:.2f}×</text>')
        y += 12
    size = f"{left + 2 * width + gap + 30} {y + 6}"
    style = ("text{font:13px system-ui,sans-serif;fill:#191919}.b{font-weight:600}.g{fill:#257de0}.r{fill:#ec4647}.n{fill:#999}.l{stroke:#999}"
             "@media(prefers-color-scheme:dark){text{fill:#efefef}.g{fill:#338ced}.r{fill:#eb6263}}")
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size}" width="{size.split()[0]}" role="img" '
            f'aria-label="Average speed and memory of optimalloc against six other allocators"><style>{style}</style>{"".join(out)}</svg>\n')


def frame():
    took = defaultdict(list)
    for line in open(f"{RESULTS}/frame.tsv"):
        name, huge, _, first, middle, slowest = line.split("\t")
        took[name, huge].append((float(first), float(middle), float(slowest)))
    rows = []
    for name in [OURS] + OTHERS:
        cells = [f"{statistics.median(column):.2f}" for huge in "10" for column in list(zip(*took[name, huge]))[1:]]
        rows.append([name] + cells)
    return table(["", "median", "slowest", "median, no huge pages", "slowest, no huge pages"], rows)


def machine(part):
    path = f"{RESULTS}/{part}.machine"
    return f"Measured on: {open(path).read().strip()}.\n\n" if os.path.exists(path) else ""


def main():
    suites = [(title, Suite(f"{RESULTS}/{name}.tsv")) for name, title in SUITES if os.path.exists(f"{RESULTS}/{name}.tsv")]
    text = HEAD + "\n## Averages\n\n" + CHART + overview(suites) + "\n\n## Against the best allocator in each test\n\n"
    text += "The number of rows in which optimalloc is better than all others, within 2% of the best, or worse.\n\n"
    text += table(["", "speed: better", "level", "worse", "memory: better", "level", "worse"],
                  [[f"{title}, {s.rounds} rounds"] + counts(s, "speed") + counts(s, "memory") for title, s in suites]) + "\n"
    names = {title: name for name, title in SUITES}
    for title, suite in suites:
        text += f"\n## {title}\n\n{machine(names[title])}### Speed\n\n{full(suite, 'speed')}\n\n### Peak memory in MiB\n\n{full(suite, 'memory')}\n"
        for (name, workload), times in suite.failed.items():
            text += f"\n{name} crashed in {workload} in {times} of {suite.rounds} rounds. Its values are from the other rounds.\n"
    if os.path.exists(f"{RESULTS}/frame.tsv"):
        text += f"\n## An 8 MiB frame\n\n{machine('frame')}Milliseconds to allocate, fill and free 8 MiB, over 60 iterations.\n\n{frame()}\n"
    open(f"{ROOT}/BENCHMARKS.md", "w").write(text)
    open(f"{RESULTS}/overview.svg", "w").write(chart(suites))
    readme = open(f"{ROOT}/README.md").read()
    made = re.sub(r"(<!-- overview -->).*?(<!-- /overview -->)", lambda m: f"{m[1]}\n{summary(suites)}\n{m[2]}", readme, flags=re.S)
    open(f"{ROOT}/README.md", "w").write(made)
    for title, s in suites:
        print(title, s.rounds, "rounds; speed won, level, lost:", *counts(s, "speed"), "; memory:", *counts(s, "memory"))
    print(overview(suites))


main()
