# Offline application API discovery

`discover.py CAVE INDEX ENTRY INSTALLED_SOURCE_DIR PACKAGE [SYMBOL]` searches a
saved local API index, then inspects the installed source. Without `SYMBOL` it
prints the module API as before. With an exact symbol name it searches that
package's snapshot and prints the current symbol inspection JSON. For example:

```sh
python3 discover.py "$CAVE" index.json app/main.cave packages/granite/src granite listen
python3 discover.py "$CAVE" index.json app/main.cave packages/quartz/src quartz append_html_text
python3 discover.py "$CAVE" index.json app/main.cave std sqlite prepare
python3 discover.py "$CAVE" index.json app/main.cave std sqlite no_such_api
```

The index must contain exports for these packages; paths above are relative to the
repository root. These include APIs related to `examples/granite-starter/main.cave`. Create the
index from local `cave analyze ... --export` results with `cave search --build-index`.
No network, build, or execution of the application is needed. The source directory
is supplied by the caller; the index does not identify it or establish freshness.
Use `cave verify` separately to compare the exported fingerprint with the source.

A missing package or symbol in the index, or an unresolved current inspection,
exits 1 with a diagnostic and empty stdout. Invalid invocation or a failed command
exits 2. Successful output is JSON; repeated queries over unchanged inputs produce
the same bytes. The last command above reports `symbol not found in index:
"no_such_api"` on stderr if that symbol is absent. Symbol lookup is exact and
case-sensitive; an index hit is checked against the installed source before output.

## Walk through the Granite starter APIs

From the repository root, build the compiler once, then run the walkthrough:

```sh
cargo build -p cave-cli
python3 examples/package-discovery/starter_walkthrough.py \
  "$PWD/target/debug/cave" examples/granite-starter/main.cave \
  packages/granite/src packages/quartz/src
```

Python 3 and the local compiler are required; the walkthrough itself needs no
network, C compiler, application build, or repository access beyond the supplied
entry and package sources. It exports both public APIs into a temporary directory,
constructs a fresh search index, and uses `discover.py` to search and inspect
`listen`, `request_form`, `form_required`, `append_html_text`, and
`append_json_string` relevant to the starter. The starter uses the higher-level
`append_html_text_element` for its displayed note. It checks their expected signatures and
prints one inspection JSON object per line only after every check succeeds. A
missing export, symbol, changed signature, or failed command exits nonzero with a
diagnostic and no stdout. Temporary artifacts are removed on exit. These are
representative APIs, not an exhaustive inventory of the starter's dependencies.
The search index records snapshots; inspection reads the supplied current sources,
and neither establishes authenticity. For separate fingerprint comparison use
`cave verify` as described above.
