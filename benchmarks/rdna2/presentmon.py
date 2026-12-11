"""Summarize one application swap chain from a PresentMon legacy CSV."""

import argparse
import csv
import json
import math
import statistics
from pathlib import Path


COLUMNS = (
    "processid", "swapchainaddress", "timeinseconds", "msbetweenpresents",
    "dropped", "msbetweendisplaychange",
)


def number(value, field):
    try:
        result = float(value)
    except (ValueError, TypeError):
        raise ValueError(f"Invalid {field}: {value!r}") from None
    if not math.isfinite(result):
        raise ValueError(f"Non-finite {field}: {value!r}")
    return result


def summarize(intervals):
    ordered = sorted(intervals)
    count = len(ordered)
    slowest = ordered[-math.ceil(count / 100):]
    return {
        "intervals": count,
        "average_fps": count * 1000 / math.fsum(ordered),
        "one_percent_low_fps": 1000 / statistics.fmean(slowest),
        "frame_time_ms": {
            f"p{p:g}": ordered[math.ceil(p * count / 100) - 1]
            for p in (50, 95, 99, 99.9)
        },
        "hitches": {
            f"over_{threshold:g}_ms": sum(value > threshold for value in ordered)
            for threshold in (25, 100 / 3, 50, 100)
        },
    }


def read_chain(source, pid, swap_chain):
    reader = csv.reader(source, strict=True)
    header = next(reader, [])
    names = [name.strip().casefold() for name in header]
    missing = [name for name in COLUMNS if name not in names]
    if missing:
        raise ValueError(f"Expected a legacy PresentMon CSV. Missing: {', '.join(missing)}")
    if len(set(names)) != len(names):
        raise ValueError("CSV contains duplicate column names")
    indexes = [names.index(name) for name in COLUMNS]
    rows = []
    chain = None
    for row in reader:
        if not row:
            continue
        if len(row) != len(names):
            raise ValueError(f"Malformed row at CSV line {reader.line_num}")
        process, address, timestamp, present, dropped, display = (
            row[index].strip() for index in indexes
        )
        if pid is not None and process != str(pid):
            continue
        if swap_chain is not None and address.casefold() != swap_chain.casefold():
            continue
        key = (process, address.casefold())
        if chain is None:
            chain = key
        if key != chain:
            raise ValueError("Multiple processes or swap chains; specify --pid and/or --swap-chain")
        if not process.isdecimal() or not address:
            raise ValueError(f"Missing process or swap-chain identity at line {reader.line_num}")
        if dropped not in {"0", "1"}:
            raise ValueError(f"Invalid Dropped value at CSV line {reader.line_num}")
        rows.append((number(timestamp, "TimeInSeconds"), present, dropped == "1", display))
    if not rows:
        raise ValueError("No rows match the requested process and swap chain")
    return chain, rows


def analyze(source, pid=None, swap_chain=None, min_intervals=300, min_seconds=60):
    (process, address), rows = read_chain(source, pid, swap_chain)
    timestamps = [row[0] for row in rows]
    if any(b <= a for a, b in zip(timestamps, timestamps[1:])):
        raise ValueError("Selected Present timestamps must strictly increase")
    duration = timestamps[-1] - timestamps[0]
    if len(rows) < max(2, min_intervals + 1) or duration < min_seconds:
        raise ValueError(
            f"Capture has {len(rows) - 1} intervals across {duration:.3f}s. "
            f"Required: {min_intervals} intervals and {min_seconds:g}s."
        )
    # The first present interval can start before the capture window.
    presented = [number(row[1], "MsBetweenPresents") for row in rows[1:]]
    if any(value <= 0 for value in presented):
        raise ValueError("Selected present intervals must be positive after the first row")

    displayed = []
    display_rows = [row for row in rows if not row[2]]
    for row in display_rows[1:]:
        if row[3].casefold() not in {"", "na", "n/a"}:
            interval = number(row[3], "MsBetweenDisplayChange")
            if interval > 0:
                displayed.append(interval)
    expected_display_intervals = max(0, len(display_rows) - 1)
    return {
        "process_id": int(process),
        "swap_chain": address,
        "present_rows": len(rows),
        "present_timestamp_span_seconds": duration,
        "dropped_presents": len(rows) - len(display_rows),
        "dropped_present_fraction": (len(rows) - len(display_rows)) / len(rows),
        "present_timing": summarize(presented),
        "unavailable_display_intervals": expected_display_intervals - len(displayed),
        "display_change_timing": (
            summarize(displayed) if displayed and len(displayed) == expected_display_intervals else None
        ),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path, help="PresentMon --v1_metrics CSV, with dropped rows retained")
    parser.add_argument("--pid", type=int, help="recorded process ID, if multiple processes are present")
    parser.add_argument("--swap-chain", help="recorded game swap-chain address, if the trace has more than one")
    parser.add_argument("--min-intervals", type=int, default=300)
    parser.add_argument("--min-seconds", type=float, default=60)
    args = parser.parse_args()
    if args.min_intervals < 1 or not math.isfinite(args.min_seconds) or args.min_seconds < 0:
        parser.error("--min-intervals must be positive and --min-seconds must be finite and nonnegative")
    try:
        with args.csv.open(encoding="utf-8-sig", newline="") as source:
            report = analyze(source, args.pid, args.swap_chain, args.min_intervals, args.min_seconds)
    except (OSError, UnicodeError, ValueError, csv.Error) as error:
        parser.exit(2, f"{parser.prog}: {error}\n")
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
