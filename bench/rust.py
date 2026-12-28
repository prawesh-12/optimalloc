#!/usr/bin/env python3
"""Usage: rust.py FOLDER ROUNDS OUT. Runs each workload of a suite with each allocator.

Every measurement is a new process. The order of the allocators rotates, so that slow changes of the machine affect all of
them alike. The size of the environment is random, because it moves the stack, which can change a result by a few percent.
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
                    # Through a shell, because the peak memory of a process starts with that of the parent it was forked from.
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
