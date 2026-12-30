#!/usr/bin/env python3
"""Summarize GPU-completed renders and emulated game frames separately.

Pass the original --frame-log file(s), with identical --start and --stop game
frame numbers for a paired comparison. Includes interpolated renders. Mailbox
presentation may discard renders, so these numbers do not measure monitor FPS.
"""
import argparse
import csv
import math
import sys
from pathlib import Path
from statistics import fmean, median


def fps(stamps):
    intervals = [b - a for a, b in zip(stamps, stamps[1:])]
    if not intervals or min(intervals) <= 0:
        raise ValueError("Need strictly increasing timestamps for at least two frames")
    intervals.sort(reverse=True)

    def low(denominator):
        return 1_000_000 / fmean(intervals[:math.ceil(len(intervals) / denominator)])

    return (len(intervals), 1_000_000 / fmean(intervals), low(100), low(1000), intervals[0] / 1000)


def summary(path, start, stop):
    """Select a half-open range. Never interpolate missing GPU timestamps."""
    ends = []
    work = []
    gpu = []
    blended = 0
    first = last = None
    with path.open(newline="") as handle:
        reader = csv.reader(handle)
        fields = next(reader)
        frame, shown, end, cpu, cost, blend = map(
            fields.index, ("game_frame", "shown", "gpu_end_us", "cpu_us", "gpu_us", "blended")
        )
        for row in reader:
            n = int(row[frame])
            if n < start or (stop is not None and n >= stop) or row[shown] != "1":
                continue
            if not row[end] or not row[cost]:
                raise ValueError(f"Missing GPU time for frame {n}. Choose a complete interval.")
            if first is None:
                first = n
            last = n
            ends.append(int(row[end]))
            work.append(int(row[cpu]))
            gpu.append(int(row[cost]))
            blended += int(row[blend])
    if first is None or (stop is not None and (first > start + 1 or last < stop - 2)):
        raise ValueError(f"Requested range not covered. Observed {first} through {last}")
    with Path(str(path) + ".game.csv").open(newline="") as handle:
        arrivals = []
        for row in csv.DictReader(handle):
            n = int(row["game_frame"])
            if n < start or (stop is not None and n >= stop):
                continue
            if stop is not None and n != start + len(arrivals):
                raise ValueError(f"Missing or duplicate game frame near {n}")
            arrivals.append(int(row["at_us"]))
        if stop is not None and len(arrivals) != stop - start:
            raise ValueError("Game arrivals do not cover the requested range")
    return (*fps(ends), median(work), median(gpu), blended * 100 / len(ends), *fps(arrivals))


HEADERS = ("render_intervals", "render_fps", "low_1", "low_0.1", "worst_ms",
           "median_cpu_us", "median_gpu_us", "blended_percent", "game_intervals",
           "arrival_fps", "arrival_low_1", "arrival_low_0.1", "arrival_worst_ms")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("paths", nargs="+", type=Path)
    parser.add_argument("--start", type=int, default=1, help="first game frame")
    parser.add_argument("--stop", type=int, help="first game frame to exclude")
    args = parser.parse_args()
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(("file", *HEADERS))
    for path in args.paths:
        try:
            values = summary(path, args.start, args.stop)
        except (OSError, ValueError, KeyError, IndexError, StopIteration) as error:
            parser.error(f"{path} - {error}")
        writer.writerow([str(path), *(round(v, 3) for v in values)])


if __name__ == "__main__":
    main()
