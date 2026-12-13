#!/usr/bin/env bash
# Inspect a locally built starter before starting it.
set -u
if [ "$#" -ne 1 ]; then
  echo 'preflight: supply the path to the built starter executable' >&2
  exit 1
fi
if [ ! -f "$1" ] || [ ! -x "$1" ]; then
  echo "preflight: missing or non-executable starter: $1; build it and check its permissions" >&2
  exit 1
fi
if ! command -v ldd >/dev/null 2>&1; then
  echo 'preflight: ldd is unavailable; install or provide the Linux dependency inspector in PATH' >&2
  exit 1
fi
# Prefix relative paths so an executable named like an option is not treated as one.
case $1 in /*) exe=$1 ;; *) exe=./$1 ;; esac
if ! deps=$(ldd "$exe" 2>&1); then
  echo "preflight: cannot inspect runtime dependencies for $1: $deps" >&2
  exit 1
fi
if [[ $deps == *'not found'* ]]; then
  echo "preflight: missing runtime dependency for $1: $deps" >&2
  exit 1
fi
printf 'Dependency check passed.\n'
