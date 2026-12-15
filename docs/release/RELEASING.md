# Releasing a Cave beta

This is the procedure for turning a verified local candidate into a beta
release under ADR 0169. It is not shipped in the archive. Tagging and
publication each need the owner's explicit approval; nothing below runs
on its own.

## 1. Prepare and verify a candidate

1. Put the release commits on a local branch, for example
   `beta/0.1.0-beta.N-candidate`, based on master. This includes the
   version in `Cargo.toml`, `Cargo.lock` (six workspace entries),
   `quarry/quarry.cave` and the example JSON in `docs/ai/INTERFACE.md`
   (`"version"`), and the release notes. `git grep` for the previous
   version should then find only history.
2. Run the full gate on a clean clone of the exact commit:
   `cargo fmt --all -- --check`,
   `cargo clippy --workspace --all-targets -- -D warnings` and
   `cargo test --workspace`. Then have the commit independently reviewed.
3. On the reference machine (Debian 13), make a clean clone of a bundle
   of that commit. Run `tools/release/build-archive.sh <new-dir>` there.
   Record the archive's SHA-256 from the `.sha256` file. `BUILD-INFO`
   must name the commit and have no "source tree: modified" line.
4. Run the five ADR 0169 gates against that archive. Run gates 1–3 in
   fresh `debian:trixie-slim` containers as an unprivileged user with no
   Rust. Gate 4 needs two model size classes, each with only its own
   unpacked copy and a held-out task. Gate 5 is the policy files and
   `sha256sum -c MANIFEST.sha256`.
5. Record the commit, the SHA-256 and every gate's observed output in
   `docs/release/beta-0.1-readiness.md`, in a commit on top of the
   candidate. That file is not shipped, so recording does not change
   the archive.

Any change to a shipped file makes a new candidate: repeat steps 2–5.
Record each candidate in its own section, so the tag decision names the
exact bytes that were tested.

### GitHub mirror and archive provenance

For a GitHub release, push the reviewed source to the project's Gitea
`origin` first. From the registered Cave checkout run `ghpush preview`,
then `ghpush` using its incremental commit messages. The public mirror has
its own history. Record both source commits and run the clean-clone gate
and steps 3–5 above on the public commit. Its hash must match the
archive's `BUILD-INFO`. Publish subsequent evidence commits to the mirror
after tagging the verified commit.

## 2. Tag (owner approval required)

Check first that the tag will name the archive's source commit:

```sh
tar xzf cave-0.1.0-beta.N-linux-x86_64.tar.gz -O \
  cave-0.1.0-beta.N-linux-x86_64/BUILD-INFO | grep '^source:'
sha256sum -c cave-0.1.0-beta.N-linux-x86_64.tar.gz.sha256
```

Then create an annotated tag (or a signed one, with `-s`) on the
**source commit**, not on the later evidence commit:

```sh
git tag -a v0.1.0-beta.N <source-commit> -m "Cave 0.1.0-beta.N"
git push origin v0.1.0-beta.N
```

Here and below, `origin` is Gitea. For a mirrored release, fetch the
verified commit from the local public clone into the source checkout
before tagging it. Use `ghpush tag v0.1.0-beta.N -m "Cave 0.1.0-beta.N"`
to tag that same commit on GitHub.

## 3. Bring master up to date

Pushing master needs the owner's approval, as the tag does. The
candidate branch is master plus the release commits. If master has not
moved since, master fast-forwards to the evidence commit:

```sh
git checkout master
git merge --ff-only beta/0.1.0-beta.N-candidate
git push origin master
```

If master has moved, merge the candidate branch instead. Never rebase or
force-push a tagged commit.

## 4. Publish (owner approval required)

Publish the archive the gates verified and its `.sha256` file. Before
uploading, check that its SHA-256 equals the one in the readiness record.
A rebuild may be published only if its SHA-256 matches. The release
notes are the archive's `RELEASE-NOTES.md`. From the registered checkout,
publish the tagged GitHub prerelease through `ghpush`:

```sh
ghpush release v0.1.0-beta.N --prerelease --title "Cave 0.1.0-beta.N" \
  --notes-file "$assets/RELEASE-NOTES.md" \
  --asset "$assets/cave-0.1.0-beta.N-linux-x86_64.tar.gz" \
  --asset "$assets/cave-0.1.0-beta.N-linux-x86_64.tar.gz.sha256"
```

Download both published assets and verify them with `sha256sum -c`.

## 5. After the release

- Start the next development version only by an explicit commit. After
  `v0.1.0-beta.1`, keep the shared toolchain version at `0.1.0-beta.1`
  until the next release candidate. Identify interim builds as
  `master@<short-commit>`, for example `master@4790bbb`. For that build,
  `cave --version` prints `cave 0.1.0-beta.1 (commit 4790bbb39604)`
  and `quarry --version` prints `quarry 0.1.0-beta.1`.
- Record the tag and the publication in the readiness record and in
  `docs/STATUS.md`.
