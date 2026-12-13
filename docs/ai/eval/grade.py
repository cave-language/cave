#!/usr/bin/env python3
"""Grade one locally trusted, single-file answer against the bundled corpus."""
import argparse
import json
import math
import os
from pathlib import Path
import selectors
import signal
import subprocess
import tempfile
import time

CORPUS = Path(__file__).resolve().with_name("tasks.json")


def run(argv, cwd, timeout, limit):
    env = os.environ.copy()
    env["TMPDIR"] = str(cwd)
    try:
        proc = subprocess.Popen(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                start_new_session=True)
    except OSError:
        return {"status": "launch_failure", "exit": None}, b""
    streams = {"stdout": bytearray(), "stderr": bytearray()}
    reason = None
    deadline = time.monotonic() + timeout
    with selectors.DefaultSelector() as sel:
        for name in streams:
            pipe = getattr(proc, name)
            os.set_blocking(pipe.fileno(), False)
            sel.register(pipe, selectors.EVENT_READ, name)
        while sel.get_map():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                reason = "timeout"
                break
            for key, _ in sel.select(remaining):
                data = os.read(key.fileobj.fileno(), min(65536, limit + 1))
                if not data:
                    sel.unregister(key.fileobj)
                    key.fileobj.close()
                else:
                    buf = streams[key.data]
                    buf.extend(data)
                    if len(buf) > limit:
                        reason = "output_limit"
                        break
            if reason:
                break
        if not reason:
            try:
                proc.wait(timeout=max(0, deadline - time.monotonic()))
            except subprocess.TimeoutExpired:
                reason = "timeout"
        if reason:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        # Close inherited pipes without waiting for descendants to release them.
        for key in list(sel.get_map().values()):
            key.fileobj.close()
        proc.wait()
    if reason:
        return {"status": reason, "exit": None}, b""
    return {"status": "completed", "exit": proc.returncode}, bytes(streams["stdout"])


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("duplicate key")
        result[key] = value
    return result


def grade(args):
    result = {"schema_version": 1, "task_id": args.task_id, "passed": False,
              "reason": "internal_error", "check": None, "build": None,
              "run": None, "assertions": None}
    def fail(reason):
        result["reason"] = reason
        return result
    try:
        try:
            corpus = json.loads(CORPUS.read_text(encoding="utf-8"), object_pairs_hook=unique_object)
            if not isinstance(corpus, dict) or type(corpus.get("schema_version")) is not int or corpus.get("schema_version") != 1 or not isinstance(corpus.get("tasks"), list):
                return fail("invalid_corpus")
            tasks = corpus["tasks"]
            if any(not isinstance(t, dict) or not isinstance(t.get("id"), str) or not isinstance(t.get("kind"), str) or not isinstance(t.get("accept"), dict) for t in tasks):
                return fail("invalid_corpus")
            for item in tasks:
                if item["kind"] in ("generate", "repair"):
                    accept = item["accept"]
                    if not ({"stdout", "exit"} & accept.keys()):
                        return fail("invalid_corpus")
                    if "stdout" in accept:
                        if not isinstance(accept["stdout"], str):
                            return fail("invalid_corpus")
                        accept["stdout"].encode("utf-8")
                    if "exit" in accept and (type(accept["exit"]) is not int or not 0 <= accept["exit"] <= 255):
                        return fail("invalid_corpus")
            ids = [t["id"] for t in tasks]
            if len(ids) != len(set(ids)):
                return fail("invalid_corpus")
            task = next((t for t in tasks if t["id"] == args.task_id), None)
            if task is None:
                return fail("unknown_task")
            if task["kind"] not in ("generate", "repair"):
                return fail("unsupported_kind")
            oracle = task.get("accept")
            if not isinstance(oracle, dict) or not ({"stdout", "exit"} & oracle.keys()):
                return fail("invalid_corpus")
            if "stdout" in oracle and not isinstance(oracle["stdout"], str):
                return fail("invalid_corpus")
            if "exit" in oracle and (type(oracle["exit"]) is not int or not 0 <= oracle["exit"] <= 255):
                return fail("invalid_corpus")
            expected = oracle["stdout"].encode("utf-8") if "stdout" in oracle else None
        except (OSError, ValueError, UnicodeError, RecursionError):
            return fail("invalid_corpus")
        try:
            answer = Path(args.answer).resolve(strict=True).read_bytes()
        except (OSError, ValueError):
            return fail("answer_unreadable")
        compiler = str(Path(args.compiler).resolve())
        with tempfile.TemporaryDirectory(prefix="cave-grade-") as tmp:
            work = Path(tmp)
            source = work / "answer.cave"
            binary = work / "answer.bin"
            source.write_bytes(answer)
            for stage, command in (("check", [compiler, "check", str(source)]),
                                   ("build", [compiler, "build", str(source), "-o", str(binary)])):
                outcome, _ = run(command, work, args.timeout, args.output_limit)
                result[stage] = outcome
                if outcome["status"] != "completed":
                    return fail(outcome["status"])
                if outcome["exit"] != 0:
                    return fail(stage + "_failure")
            if not binary.is_file() or not os.access(binary, os.X_OK):
                return fail("missing_executable")
            outcome, stdout = run([str(binary)], work, args.timeout, args.output_limit)
            result["run"] = outcome
            if outcome["status"] != "completed":
                return fail(outcome["status"])
            if outcome["exit"] < 0:
                return fail("program_signal")
            assertions = {"stdout": None if expected is None else stdout == expected,
                          "exit": None if "exit" not in oracle else outcome["exit"] == oracle["exit"]}
            result["assertions"] = assertions
            if assertions["stdout"] is False:
                return fail("stdout_mismatch")
            if assertions["exit"] is False:
                return fail("exit_mismatch")
            result["passed"] = True
            result["reason"] = "passed"
            return result
    except Exception:
        return fail("internal_error")


def positive_float(value):
    parsed = float(value)
    if not math.isfinite(parsed) or parsed <= 0:
        raise argparse.ArgumentTypeError("must be finite and positive")
    return parsed


def positive_int(value):
    parsed = int(value)
    if parsed <= 0:
        raise argparse.ArgumentTypeError("must be positive")
    return parsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task_id")
    parser.add_argument("answer")
    parser.add_argument("compiler")
    parser.add_argument("--timeout", type=positive_float, default=10.0, help="seconds per process (default: 10)")
    parser.add_argument("--output-limit", type=positive_int, default=1048576, help="bytes per stream per process (default: 1048576)")
    args = parser.parse_args()
    result = grade(args)
    print(json.dumps(result, ensure_ascii=True, separators=(",", ":")))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
