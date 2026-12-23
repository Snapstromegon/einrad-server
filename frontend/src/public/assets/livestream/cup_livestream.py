#!/usr/bin/env python3
"""Writes the current act to text files for a livestream overlay.

Python 3 standard library only:
    python3 cup_livestream.py --url https://example.org --out-dir overlay

Only public endpoints are used, so the start list has to be published. While
something is wrong the files stay as they are and error.txt says what.
"""

import argparse
import json
import os
import sys
import time
import urllib.request

VERSION = "1.0.0"
FILES = (
    "fahrer_kuer_name.txt",
    "kuer_name.txt",
    "verein_name.txt",
    "agegrp.txt",
    "strnmr.txt",
)


def fetch(url, path):
    with urllib.request.urlopen(url.rstrip("/") + path, timeout=10) as response:
        return json.load(response)


def write(out_dir, name, content):
    """Atomically, so the overlay never reads half a file."""
    target = os.path.join(out_dir, name)
    temp = target + ".tmp"
    with open(temp, "w", encoding="utf-8", newline="") as file:
        file.write(content)
    os.replace(temp, target)


def starts(timeplan):
    """The `(status, act or None, start number)` of every act and final slot."""
    for item in timeplan["items"]:
        for slot in item["timeplan_entry"].get("Acts", {}).get("slots", []):
            if "Act" in slot:
                act = slot["Act"]
                yield act["status"], act, act["start_number"]
            elif "Finalist" in slot:
                place = slot["Finalist"]
                # The place's number: the placed act has another in its heat.
                yield place["status"], place["act"], place["start_number"]


def texts(act, number):
    """The content of the files, as in `FILES`, for an act of `/startlist`
    starting with `number`."""
    riders = [p for p in act["participants"] if not p["is_replacement"]]
    if act["act_type"].startswith("group"):
        names = act["group_name"]
    else:
        names = " und ".join(f"{p['firstname']} {p['lastname']}" for p in riders)
    clubs = " / ".join(dict.fromkeys(p["club_name"] for p in riders))
    if act["under_age"] is not None:
        age_group = f"U{act['under_age']:g}"
    elif act["min_age"] is not None:
        age_group = f"{act['min_age']:g}+"
    else:
        age_group = ""
    return (
        names,
        act["name"],
        clubs,
        age_group,
        "" if number is None else str(number),
    )


def current(url):
    """The new content of the files, or `None` to keep them."""
    slots = list(starts(fetch(url, "/api/query/predict_timeplan?public=true")))
    for status, act, number in slots:
        if status == "Started" and act:
            startlist = {a["id"]: a for a in fetch(url, "/api/query/startlist")}
            return texts(startlist[act["id"]], number)
    statuses = {status for status, _, _ in slots}
    # Before the first start and after the end; in between the last act stays.
    if statuses <= {"Planned"} or statuses <= {"Ended"}:
        return ("",) * len(FILES)
    return None


def cycle(url, out_dir):
    """One update of the files and of error.txt."""
    error = ""
    try:
        content = current(url)
        if content is not None:
            for name, text in zip(FILES, content):
                write(out_dir, name, text)
    # Whatever goes wrong, the next cycle tries again.
    except Exception as e:
        error = f"{type(e).__name__}: {e}"
    write(out_dir, "error.txt", error)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--url", required=True, help="server base URL")
    parser.add_argument("--out-dir", required=True, help="where the files go")
    parser.add_argument("--interval", type=float, default=2, help="seconds")
    parser.add_argument("--version", action="version", version=VERSION)
    args = parser.parse_args()
    os.makedirs(args.out_dir, exist_ok=True)
    while True:
        try:
            cycle(args.url, args.out_dir)
        except OSError as e:
            print(e, file=sys.stderr)
        time.sleep(args.interval)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
