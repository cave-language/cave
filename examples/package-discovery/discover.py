#!/usr/bin/env python3
"""Find an installed package or symbol offline, then inspect its public API."""
import json
import subprocess
import sys


def main():
    if len(sys.argv) not in (6, 7):
        print("usage: discover.py CAVE INDEX ENTRY INSTALLED_SOURCE_DIR PACKAGE [SYMBOL]", file=sys.stderr)
        return 2
    cave, index, entry, source_dir, package = sys.argv[1:6]
    symbol = sys.argv[6] if len(sys.argv) == 7 else None
    if not package:
        print("package name must not be empty", file=sys.stderr)
        return 2
    if symbol == "":
        print("symbol name must not be empty", file=sys.stderr)
        return 2
    try:
        offset = 0
        while True:
            page = json.loads(subprocess.check_output(
                [cave, "search", "--list-packages", index, "--offset", str(offset)]
            ))
            if package in page["packages"]:
                break
            if page["next_offset"] is None:
                print("package not found in index: " + json.dumps(package), file=sys.stderr)
                return 1
            offset = page["next_offset"]
        if symbol is not None:
            matches = json.loads(subprocess.check_output([
                cave, "search", "--index", index, "--package", package, "--symbol", symbol
            ]))
            if not matches["results"]:
                print("symbol not found in index: " + json.dumps(symbol), file=sys.stderr)
                return 1
        query = package if symbol is None else package + "::" + symbol
        result = json.loads(subprocess.check_output([
            cave, "analyze", entry, "--dep", package + "=" + source_dir,
            "--inspect", query, "--json"
        ]))
        if not result.get("resolved") or result.get("module") != package:
            print("package inspection did not resolve: " + json.dumps(package), file=sys.stderr)
            return 1
        print(json.dumps(result, ensure_ascii=True))
        return 0
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError) as error:
        print("discovery failed: " + str(error), file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
