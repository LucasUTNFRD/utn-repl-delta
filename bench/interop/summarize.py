#!/usr/bin/env python3
"""Summarize one or more (optionally gzip-compressed) PR01 evidence files."""

import argparse
import gzip
import json
import math
from pathlib import Path
from statistics import median

PHASES = ("login", "callback", "sample_write")


def percentile(values, fraction):
    ordered = sorted(values)
    return ordered[math.ceil(len(ordered) * fraction) - 1]


def summarize_round(row):
    errors = sum("error" in request for phase in PHASES for request in row[phase])
    timeouts = sum(request.get("error") == "TimeoutError"
                   for phase in PHASES for request in row[phase])
    verified = all(row.get(key) is True for key in
                   ("sessions_verified", "samples_verified", "sender_ok", "pss_overlap"))
    for phase in PHASES:
        requests = row[phase]
        verified &= len(requests) == row["cohort"]
        verified &= len({request["started"] for request in requests}) == len(requests)
        verified &= all(("error" in request) != ("ns" in request) for request in requests)
    launch = [a["ns"] + b["ns"] for a, b in zip(row["login"], row["callback"])
              if "ns" in a and "ns" in b]
    writes = [sample["ns"] for sample in row["sample_write"] if "ns" in sample]
    peaks = []
    covered_phases = set()
    expected_processes = {"web_kib", "sender_kib"}
    if row["condition"] != "plain":
        expected_processes.add("sample_sidecar_kib")
    for sample in row["pss"]:
        if sample["phase"] not in PHASES:
            continue
        components = [sample.get(key) for key in expected_processes]
        if all(isinstance(value, int) and value > 0 for value in components):
            peaks.append(sum(components))
            covered_phases.add(sample["phase"])
    verified &= covered_phases == set(PHASES)
    return {
        "launch_p95": percentile(launch, 0.95) / 1e6 if launch else None,
        "write_p95": percentile(writes, 0.95) / 1e6 if writes else None,
        "write_p99": percentile(writes, 0.99) / 1e6 if writes else None,
        "pss": max(peaks) / 1024 if peaks else None,
        "errors": errors, "timeouts": timeouts, "unverified": not verified,
        "start_skew": max(max(request["started"] for request in row[phase])
                          - min(request["started"] for request in row[phase])
                          for phase in PHASES if row[phase]) / 1e6
        if any(row[phase] for phase in PHASES) else None,
    }


def evidence(path):
    with (gzip.open(path, "rt") if path.suffix == ".gz" else path.open()) as file:
        return [json.loads(line) for line in file]


def range_summary(rows, key):
    measured = [row[key] for row in rows if row[key] is not None]
    if not measured:
        return "unmeasured"
    return f"{median(measured):.1f} ({min(measured):.1f}–{max(measured):.1f})"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("evidence", type=Path, nargs="+")
    args = parser.parse_args()
    print("| Condition | Clients | Runs | Launch p95 ms | Write p95 ms | Write p99 ms | Peak PSS MiB | Start skew ms | HTTP errors | Timeouts | Unverified | Result |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |")
    invalid = False
    for path in args.evidence:
        metadata, *rows = evidence(path)
        expected = {(cohort, pair, condition)
                    for cohort in metadata["cohorts"]
                    for pair in range(1, metadata["pairs"] + 1)
                    for condition in (metadata["variant"], "plain")}
        recorded = {(row["cohort"], row["pair"], row["condition"]) for row in rows}
        invalid |= recorded != expected or len(rows) != len(expected)
        for cohort in metadata["cohorts"]:
            for condition in (metadata["variant"], "plain"):
                trials = [summarize_round(row) for row in rows
                          if row["condition"] == condition and row["cohort"] == cohort]
                errors, timeouts, unverified = (
                    sum(row[key] for row in trials) for key in ("errors", "timeouts", "unverified")
                )
                metrics = (range_summary(trials, key) for key in
                           ("launch_p95", "write_p95", "write_p99", "pss", "start_skew"))
                label = condition if condition != "plain" else f"plain ({metadata['variant']} sweep)"
                limits = []
                if condition != "plain" and cohort == 150:
                    if any((row["write_p95"] or 0) > 1000 for row in trials):
                        limits.append("write p95 > 1 s")
                    if any((row["pss"] or 0) > 256 for row in trials):
                        limits.append("PSS > 256 MiB")
                if len(trials) != metadata["pairs"] or errors or unverified:
                    limits.append("invalid evidence")
                invalid |= bool(limits)
                cells = [label, cohort, len(trials), *metrics, errors, timeouts, unverified,
                         ", ".join(limits) if limits else "OK"]
                print("| " + " | ".join(map(str, cells)) + " |")
    return invalid


if __name__ == "__main__":
    raise SystemExit(main())
