#!/usr/bin/env python3
"""rust.py FOLDER ROUNDS OUT: runs each workload of a suite with each allocator.

Every measurement is a new process. In each round the allocators take turns, and who begins moves on from round to
round and from workload to workload, so that a machine that gets warm or busy hits all of them alike. The
environment has another length each time, as that moves the stack and can change a result by some percent.
"""
import os
import random
import subprocess
import sys

ALLOCATORS = ["optimalloc", "mailloc", "mimalloc", "jemalloc", "snmalloc", "rpmalloc", "system"]


def main():
    folder, rounds, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    listing = subprocess.run([f"{folder}/optimalloc", "--list"], capture_output=True, text=True, check=True).stdout
    workloads = [line.split("\t") for line in listing.splitlines()]
    done = set()
    if os.path.exists(out):
        done = {(row[0], row[1], row[6]) for row in (line.rstrip("\n").split("\t") for line in open(out))}
    with open(out, "a") as results:
        for turn in range(rounds):
            for number, (_, workload, _, better) in enumerate(workloads):
                first = (turn + number) % len(ALLOCATORS)
                for allocator in ALLOCATORS[first:] + ALLOCATORS[:first]:
                    if (allocator, workload, str(turn)) in done:
                        continue
                    # A shell in between, or the peak memory of a large parent would count for the child.
                    run = subprocess.run(
                        ["/bin/sh", "-c", '"$0" "$@"; exit $?', f"{folder}/{allocator}", "--workload", workload],
                        capture_output=True, text=True, timeout=600,
                        env=dict(os.environ, PADDING="x" * random.randrange(4096)))
                    if run.returncode:
                        print("failed:", allocator, workload, "round", turn, run.stderr[-200:].strip(), flush=True)
                        results.write("\t".join([allocator, workload, "failed", "0", "", "0", str(turn), better]) + "\n")
                    for line in run.stdout.splitlines():
                        fields = line.split("\t")
                        if len(fields) == 6 and not run.returncode:
                            results.write("\t".join([allocator] + fields[1:] + [str(turn), better]) + "\n")
                    results.flush()


main()
