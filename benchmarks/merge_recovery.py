#!/usr/bin/env python3
"""Merge a complete focused recovery run into a compatible incomplete case."""

from __future__ import annotations

import argparse
import csv
import json
import shutil
from pathlib import Path
from typing import Any

if __package__:
    from .analysis import COMPATIBILITY_FIELDS, write_report
else:
    from analysis import COMPATIBILITY_FIELDS, write_report


def _read_json(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def merge_recovery(primary: Path, recovery: Path) -> list[str]:
    primary = primary.resolve()
    recovery = recovery.resolve()
    if primary == recovery or primary in recovery.parents or recovery in primary.parents:
        raise ValueError("primary and recovery run directories must be separate")
    primary_manifest = _read_json(primary / "manifest.json")
    recovery_manifest = _read_json(recovery / "manifest.json")
    for field in COMPATIBILITY_FIELDS:
        if field == "renderer":
            continue
        if primary_manifest.get(field) != recovery_manifest.get(field):
            raise ValueError(f"incompatible {field} between primary and recovery runs")

    primary_clients = {client["id"]: client for client in primary_manifest["configuration"]["clients"]}
    recovery_clients = {client["id"]: client for client in recovery_manifest["configuration"]["clients"]}
    for client_id, client in recovery_clients.items():
        if client_id not in primary_clients:
            raise ValueError(f"recovery includes unknown client {client_id}")
        if primary_manifest.get("renderer", {}).get(client_id) != recovery_manifest.get("renderer", {}).get(client_id):
            raise ValueError(f"renderer differs for recovery client {client_id}")
        for field in ("version", "source_revision", "renderer", "window_backend", "build_command", "source_files", "command"):
            if client.get(field) != primary_clients[client_id].get(field):
                raise ValueError(f"client {client_id} differs in {field}")

    if not recovery_clients:
        raise ValueError("recovery run has no clients")
    recovery_summary = _read_json(recovery / "summary.json")
    if len(recovery_summary.get("cases", [])) != 1:
        raise ValueError("recovery run must contain exactly one case")
    recovered_case = recovery_summary["cases"][0]
    case = recovered_case["case"]
    primary_summary_path = primary / "summary.json"
    primary_summary = _read_json(primary_summary_path)
    matches = [record for record in primary_summary["cases"] if record.get("case") == case]
    if len(matches) != 1:
        raise ValueError("primary run must contain exactly one matching case")
    original_case = matches[0]
    for client_id in recovery_clients:
        recovered = recovered_case["clients"].get(client_id, {})
        if recovered.get("status") != "complete" or recovered.get("sample_count") != 3000:
            raise ValueError(f"recovery client {client_id} lacks five complete launches")
        original = original_case["clients"].get(client_id, {})
        if original.get("status") == "complete":
            raise ValueError(f"primary client {client_id} is already complete")

    recovery_archive_dir = primary / "recovery-run"
    if recovery_archive_dir.exists():
        raise FileExistsError(f"recovery archive directory already exists: {recovery_archive_dir}")
    shutil.copytree(recovery, recovery_archive_dir)

    # Preserve the exact pre-recovery summary/CSV while replacing the incomplete case's selected data.
    case_dir = primary / f"n{case['n']}-{case['path']}"
    shutil.copy2(case_dir / "summary.json", case_dir / "primary-summary.json")
    shutil.copy2(case_dir / "frames.csv", case_dir / "primary-frames.csv")
    original_attempts = [dict(item, campaign_run_id="primary") for item in original_case["attempts"]]
    recovery_attempts = [dict(item, campaign_run_id="recovery") for item in recovered_case["attempts"]]
    original_case["attempts"] = original_attempts + recovery_attempts
    original_case["recovery_selection"] = {
        "run_directory": "recovery-run",
        "reason": "replace the invalid focus-loss launch with five fresh complete launches",
    }
    for client_id in recovery_clients:
        recovered = dict(recovered_case["clients"][client_id])
        recovered["selected_data_source"] = "recovery-run"
        recovered["selected_successful_launches"] = 5
        original_case["clients"][client_id] = recovered

    primary_frames = case_dir / "primary-frames.csv"
    recovery_frames = recovery / f"n{case['n']}-{case['path']}" / "frames.csv"
    frames_path = case_dir / "frames.csv"
    with primary_frames.open(newline="", encoding="utf-8") as stream:
        old_rows = list(csv.DictReader(stream))
    with recovery_frames.open(newline="", encoding="utf-8") as stream:
        new_rows = list(csv.DictReader(stream))
    selected_rows = [row for row in old_rows if row["client"] not in recovery_clients]
    selected_rows.extend(row for row in new_rows if row["client"] in recovery_clients)
    if len(selected_rows) != 5 * 600 * len(primary_clients):
        raise ValueError("merged frames.csv does not contain five launches per configured client")
    with frames_path.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, fieldnames=old_rows[0].keys())
        writer.writeheader()
        writer.writerows(selected_rows)
    (case_dir / "summary.json").write_text(json.dumps(original_case, indent=2) + "\n", encoding="utf-8")
    primary_summary_path.write_text(json.dumps(primary_summary, indent=2) + "\n", encoding="utf-8")

    recovery_log = {
        "schema_version": 1,
        "case": case,
        "recovery_run_directory": "recovery-run",
        "recovery_clients": sorted(recovery_clients),
        "primary_attempt_count": len(original_attempts),
        "recovery_attempt_count": len(recovery_attempts),
        "primary_invalid_attempts": [
            {"client": item["client"], "round": item["round"], "reason": item.get("reason")}
            for item in original_attempts if item["status"] != "passed"
        ],
        "selected_statistics_from": "five valid recovery launches per recovered client",
        "frames_csv": f"n{case['n']}-{case['path']}/frames.csv",
    }
    (primary / "recovery-log.json").write_text(json.dumps(recovery_log, indent=2) + "\n", encoding="utf-8")
    write_report(primary_summary_path, primary / "report.html")
    return sorted(recovery_clients)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("primary", type=Path)
    parser.add_argument("recovery", type=Path)
    args = parser.parse_args()
    clients = merge_recovery(args.primary, args.recovery)
    print(json.dumps({"merged_clients": clients}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
