#!/usr/bin/env python3
"""Build a local index and discover representative Granite starter APIs."""
import json
import pathlib
import subprocess
import sys
import tempfile


APIS = (
    ("granite", "listen", "fn listen(port: i32) -> i32"),
    ("granite", "request_form", "fn request_form(req: &Request, max_fields: i32, max_field_bytes: i32) -> FormResult"),
    ("granite", "form_required", "fn form_required(f: &Form, name: &str) -> Result<str, i32>"),
    ("quartz", "append_html_text", "fn append_html_text(out: &mut bytes, text: &str)"),
    ("quartz", "append_json_string", "fn append_json_string(out: &mut bytes, text: &str)"),
)


def main():
    if len(sys.argv) != 5:
        print("usage: starter_walkthrough.py CAVE ENTRY GRANITE_SOURCE_DIR QUARTZ_SOURCE_DIR", file=sys.stderr)
        return 2
    cave, entry, granite, quartz = sys.argv[1:]
    sources = {"granite": granite, "quartz": quartz}
    helper = pathlib.Path(__file__).with_name("discover.py")
    try:
        with tempfile.TemporaryDirectory(prefix="cave-starter-discovery-") as tmp:
            manifests = []
            for package, source in sources.items():
                export = subprocess.check_output([
                    cave, "analyze", entry, "--dep", package + "=" + source,
                    "--export", package,
                ])
                if not json.loads(export).get("resolved"):
                    raise ValueError("export did not resolve: " + package)
                manifest = pathlib.Path(tmp) / (package + ".json")
                manifest.write_bytes(export)
                manifests.append(str(manifest))
            index = pathlib.Path(tmp) / "index.json"
            index.write_bytes(subprocess.check_output([cave, "search", "--build-index", *manifests]))
            results = []
            for package, symbol, signature in APIS:
                output = subprocess.check_output([
                    sys.executable, str(helper), cave, str(index), entry,
                    sources[package], package, symbol,
                ])
                result = json.loads(output)
                if result.get("signature") != signature:
                    raise ValueError("unexpected signature: " + package + "::" + symbol)
                results.append(result)
            for result in results:
                print(json.dumps(result, ensure_ascii=True))
        return 0
    except (OSError, subprocess.CalledProcessError, ValueError, KeyError) as error:
        print("starter discovery failed: " + str(error), file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
