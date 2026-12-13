# Deploying a staged Records release

Records is an **experimental example** (see README.md). It is not production
software: it serves plain HTTP on 127.0.0.1 only, one connection at a time.
This guide describes how the staged release is meant to be installed and
operated on a Linux host with systemd. The steps marked *(tested)* are
exercised by `records_package_stages_relocates_and_operates` and by
`smoke.sh`; the rest are documented procedure, not tested automation.

## Contents of the stage

| File | Purpose |
|---|---|
| `bin/records` | the native executable |
| `smoke.sh` | checks this stage on this host *(tested)* |
| `records.service` | an example systemd unit |
| `runtime-dependencies.txt` | the shared libraries this build links |
| `BUILD-INFO` | source commit, compiler and C compiler versions |
| `MANIFEST.sha256` | checksums of every other file |
| `README.md`, `DEPLOY.md` | documentation |

The stage can be moved anywhere *(tested)*: nothing in it refers to the build
tree. Libraries are not bundled: the host needs SQLite 3 and OpenSSL
libcrypto 3.2 or later (for Argon2id).

## Install

1. Copy the stage to the host and check it: `./smoke.sh` must print `OK`.
   It verifies the checksums and libraries, then serves, restarts and backs
   up a scratch database in a temporary directory.
2. As root: install it at `/opt/records` (owned by root, not writable by the
   service), and create the service user:
   `useradd --system --no-create-home --shell /usr/sbin/nologin records`.
3. Install `records.service` as `/etc/systemd/system/records.service`, adjust
   the port (8080) if needed, then `systemctl daemon-reload` and
   `systemctl enable --now records`.
4. Add the first user *(tested)*, as the service user so the database stays
   private:
   `sudo -u records sh -c 'umask 077; /opt/records/bin/records adduser /var/lib/records/records.db alice'`
   and type the password on one line.

The database is created by the server at first start, with mode 0600 under
the unit's `UMask=0077`. Records refuses a file that is not an SQLite
database, and a database whose `records` table (or another of its tables) has
a different definition *(tested)*. It does **not** refuse an unrelated SQLite
database that has none of its tables: it adds its tables to that file. Check
the path in the unit before the first start.

## Back up and restore

- `records backup <db> <dest>` *(tested)* writes a consistent copy with SQLite
  `VACUUM INTO` while the server runs. It refuses an existing `<dest>`
  (file or symlink) and checks the copy before reporting success. Run it as
  the service user with `umask 077`: the copy holds password hashes.
- The backup and the server share the database's lock. Each waits up to 2 s
  for the other *(tested)*, and so do `adduser` and `claim`. A long backup can therefore make a request that
  writes fail with 500, and a long write can make the backup fail (exit 1).
  Retry it, or back up while traffic is low.
- Write backups to a directory only the service user (or root) can write.
  Records creates `<dest>` exclusively and refuses a symlink there. Another
  user able to write that directory could still swap the file between that
  check and the copy.
- To restore *(tested)*: stop the service, delete any `records.db-journal`,
  `records.db-wal` and `records.db-shm` beside the database (left by a crash,
  they would be applied to the restored file), copy the backup over
  `/var/lib/records/records.db` (owner `records`, mode 0600), and start the
  service. Sessions in the backup are restored too; they still expire on
  their own schedule.

## Upgrade and roll back

- Stage the new release and run its `smoke.sh`. Back up the database **with
  the installed release**: a new release refuses a database that is not yet
  migrated, so it cannot back up the old one. A release without the `backup`
  command (before ADR 0105) can instead be stopped and the database copied,
  or backed up with `sqlite3 records.db ".backup '/path/to/copy.db'"`. Then
  stop the service, swap `/opt/records` for the new stage, and start the
  service.
- A new release may migrate the database at startup (for example ADR 0103
  and ADR 0104 each changed a table) *(tested)*. Migrations are one-way: an
  older release refuses the migrated table. **To roll back, restore the
  backup taken before the upgrade** together with the old stage; changes made
  after the upgrade are lost.

## Operating

- Logs: Records writes nothing on success; failures at startup go to stderr
  (the journal). Security events are in the database's `audit` table.
- Exit status: 0 normal, 1 startup failure, 2 usage. The unit restarts it on
  failure.
- Do not change the schema by hand. The startup check compares the stored
  table definitions exactly, so even renaming a table and renaming it back
  makes Records refuse to start ("the database's tables are not this app's"):
  SQLite stores the renamed definition with the table name quoted. Restore
  from a backup instead. *(Checked by hand, 2026-12-09; not in the test
  suite.)*
- Records answers on 127.0.0.1 only. A reverse proxy must terminate TLS;
  `__Host-` cookies are `Secure`: browsers send them only over HTTPS, or to
  `localhost` in browsers that treat it as a secure context.
