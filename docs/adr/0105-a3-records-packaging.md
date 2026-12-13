# ADR 0105 — A3: a relocatable Records release, backup and deployment

Status: adopted (the Linux packaging part of A3; self-approved under the
owner's 2026-12-07 delegation, subject to independent review).

## Context

A3 needs "integration tests and Linux packaging" (CLAUDE.md §18). Records
(ADR 0101, 0103, 0104) had no release form: tests build it in the target
directory, and nothing showed that it runs away from the source tree, or how
to operate it. The dashboard demo has a stage script (`examples/dashboard-demo`),
whose relocation run is recorded in STATUS, but it does not complete the
packaging gate.

## Decision

### `packages/records/package.sh <new-directory>`

The script builds the Cave compiler in release mode, in a temporary target
directory. If `CAVE` names a compiler, it uses that instead; the tests do
this. It then builds `bin/records` and writes a stage:

| File | Content |
|---|---|
| `bin/records` | the executable |
| `smoke.sh` | the on-host check below |
| `records.service` | an example systemd unit |
| `DEPLOY.md` | install, backup, restore, upgrade, rollback and operation |
| `README.md` | the app's README |
| `runtime-dependencies.txt` | `ldd` of the build, and the library requirements |
| `BUILD-INFO` | source commit (and whether the tree was modified), compiler, C compiler, target |
| `MANIFEST.sha256` | checksums of every other file |

- The destination must not exist: nothing is merged or replaced.
- Libraries are not bundled. Records needs SQLite 3 and OpenSSL libcrypto
  3.2 or later. A static or bundled build is not attempted: OpenSSL and
  SQLite security updates should come from the host.

### `smoke.sh`

It works only in a temporary directory, in this order:
1. checks `MANIFEST.sha256`;
2. checks that `ldd` finds every library;
3. runs `bin/records` once, expecting its usage and exit status 2. The loader
   can refuse a binary even when every library is found;
4. adds a user;
5. serves on a loopback port: `GET /login` must be 200 and `GET /records`
   303;
6. restarts the server on the same database;
7. checks that the user persisted;
8. takes a backup.

It prints `OK: …`, or names the first failed step on stderr and exits 1.

### `records backup <db> <dest>`

- It writes a consistent copy with SQLite `VACUUM INTO`, which reads inside
  one transaction while the server runs. The two share the database lock;
  see the amendment on busy waits.
- `VACUUM INTO` refuses a non-empty destination ("output file already
  exists", SQLite 3.53.4) but writes into an empty file, and follows a
  symlink to it. So `<dest>` is first created with `O_CREAT | O_EXCL`
  through `fs::create_new`. An existing file or symlink is refused and left
  unchanged.
- The source must be an existing regular file and a current Records
  database; it is never created. The copy is opened again and must pass
  the table check and `PRAGMA quick_check`.
- It prints nothing.
  - Exit 0 on success.
  - Exit 2 for bad usage.
  - Exit 1 otherwise. A failed copy may leave `<dest>` behind, and it is
    never reported as a backup.
- Files are created with mode 0644 less the umask, by both `create_new` and
  SQLite. The copy holds password hashes, so DEPLOY.md and the unit use
  umask 077. A mode argument for `create_new` is a later std slice.

Restore is a file copy while the service is stopped, as DEPLOY.md describes.

### `records.service`

An example unit:
- a dedicated `records` user;
- `StateDirectory` and `RuntimeDirectory` with mode 0700;
- `UMask=0077`;
- a fixed port;
- `Restart=on-failure`;
- systemd hardening: no capabilities, `ProtectSystem=strict`, private
  `/tmp` and devices, `MemoryDenyWriteExecute`, `RestrictAddressFamilies=AF_INET`,
  `IPAddressAllow=localhost`, and a `@system-service` syscall filter without
  `@privileged` and `@resources`.

### Usage

`records` with no arguments now lists all four commands.

## Verification

- `records_package_stages_relocates_and_operates`, run in the test suite:
  - **Staging:** the script's usage exits 2, and an existing destination is
    refused and left alone. The stage has all eight files, and the
    dependency list names libsqlite3 and libcrypto.
  - **Reproducibility:** two stages from the same tree have identical
    manifests, so the binaries are byte-identical on one host and toolchain.
  - **Relocation:** the stage is moved, and its `smoke.sh` passes. A changed
    README fails the manifest check.
  - **Operation:** the moved binary adds a user, serves, and is backed up
    while serving. Records and a session cookie survive a restart. Restoring
    the backup brings back exactly the records it held.
  - **Backup refusals:** an existing destination (unchanged), a symlink
    (whose target is not created), a missing source (not created), and a
    table that is not Records' are each refused.
- **Clean-host rehearsal, Debian 13.** A fresh clone from a git bundle on the
  owner's LAN test box: gcc 14.2, OpenSSL 3.5.10, systemd 257, and Rust
  through rustup.
  - `package.sh` built the compiler and the stage in 14.7 s.
  - The moved stage's `smoke.sh` printed OK.
  - `systemd-analyze verify`, run on the unit with its paths pointed at the
    stage, reported nothing.
  - `systemd-analyze security --offline=true` rated its exposure 1.5 ("OK").
  - The unit was **not** run under systemd: that needs root on the box.
- **Cross-host limit, observed.** A stage built on the Gentoo development host
  does not run on the Debian box: the loader reports "CPU ISA level is lower
  than required". `smoke.sh` now reports this before doing anything else. A
  release must be built on the target distribution, or on one with the same
  or an older C library and CPU level. This ADR does not establish
  portability between hosts.

## Alternatives considered

- **Static linking or bundled libraries.** Rejected for now. Security fixes
  to OpenSSL and SQLite would then need a rebuild, and glibc does not support
  static linking well.
- **Copying the database file for backup.** Rejected: a copy made while the
  server writes can be torn. SQLite's online backup API would also work, but
  it needs new std bindings, while `VACUUM INTO` needs none.
- **A container image.** Not required by CLAUDE.md §17.9 ("without making
  containers mandatory"). It can come later.
- **Running the unit in the test suite.** Rejected: it needs root and systemd,
  so it is checked with `systemd-analyze` on the Debian box instead.

## Limits

- Portability between distributions is not established. Build on the target.
- The systemd unit is verified statically, and has not been run.
- The A7 production gate is not claimed: there is no TLS, it serves one
  connection at a time, it binds loopback only, and it has no upgrade
  automation.

## Amendment: startup failures say why

`DEPLOY.md` says startup failures go to stderr, which is the journal under
systemd. Before this amendment the server exited 1 with no message. It now
prints one line naming the cause:
- the database cannot be opened;
- it is not a named file;
- it does not use UTF-8 encoding;
- its tables are not this app's, or creating or migrating them failed;
- it cannot listen on the port;
- the port file cannot be written.

Signal setup failing still exits silently. `records_startup_failures_say_why`
checks three of these messages, and the existing usage test checks the open
failure.

## Amendment: review of 703b509 and 77fac4d

The review asked for changes. These were made:

1. **`file:` names (medium).** This host's SQLite enables URI filenames, so
   `records backup s.db file:uri.db` wrote the copy to `uri.db`. It left an
   empty `file:uri.db` and reported success. Every database and destination
   argument now goes through `db_path_arg`, which prefixes `./` to a name
   beginning `file:`. Other names, including `:memory:` and the empty name,
   are unchanged. std's `open` is unchanged: a program may want URIs.
2. **Busy waits (medium).** Nothing set a busy timeout, so a write during a
   backup failed at once (500), and so did a backup during a write. Serve
   and backup now set `PRAGMA busy_timeout = 2000` first, before any check
   that reads the file. The server has one thread, so a wait blocks other
   requests for up to 2 s. DEPLOY.md says what still fails.
3. **Upgrade backups (medium).** A new release refuses an unmigrated
   database, so it cannot back up the old one. DEPLOY.md now says to back
   up with the installed release, or with `sqlite3 .backup` before ADR 0105.
4. **Overclaims fixed:**
   - DEPLOY.md no longer says Records refuses every database it did not
     create. An unrelated database with none of its tables gains them.
   - The `VACUUM INTO` behaviour is corrected above.
   - STATUS cited the wrong commit for the SMTP fix.
5. **Package build.** `package.sh` builds with `--release` (-O2), and
   BUILD-INFO records `${CC:-cc}`.
6. **`smoke.sh` bounds.** Its HTTP read times out after 10 s. `stop`
   reports a server that already exited, and kills one that ignores SIGTERM
   for 5 s.
7. **Restore and destination trust.** DEPLOY.md says to delete a leftover
   journal, `-wal` or `-shm` before restoring. Backups go to a directory
   only the service user can write, because a symlink could be swapped in
   between the exclusive create and the copy.
8. **Startup message.** A file that is not an SQLite database no longer
   reads as an encoding problem.

The new test `records_backup_waits_for_locks_and_keeps_names_literal` covers
items 1 and 2. It holds an exclusive lock from another process:
- for 500 ms: the backup succeeds;
- for 4 s: the backup fails with its message;
- for 500 ms on the server: a POST succeeds.

It also checks that a `file:` destination is that literal file. Removing the
busy timeout or the `./` prefix fails the test.

One check is still untested: the copy's re-check after `VACUUM INTO` is
defence in depth, and no test makes `VACUUM INTO` succeed with a bad copy.

The re-review approved 022d48d and noted two nits, both now fixed:
- `adduser` and `claim` set the same busy timeout first. DEPLOY's step 4
  runs `adduser` while the service is up.
- `smoke.sh` lists `cut` among the tools it checks for.

