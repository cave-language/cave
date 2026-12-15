#!/usr/bin/env python3
"""Mutation fuzzer for the Cave compiler (a development tool, not shipped).

It mutates valid Cave programs taken from the repository and runs the
compiler on each mutant. It reports:

- `crash-check`: `cave check` panicked or exited with neither 0 nor 1;
- `timeout-check`, `timeout-build`: the compiler took too long;
- `build-failed-after-check`: `cave check` passed but `cave build` failed
  (other than an `extern "C"` symbol the program expects to be linked in);
- `SANITIZER` (with `--san`): a mutant that passed `check` was built with
  `-fsanitize=address,undefined` and run, and a sanitizer reported an error.
  Cave's own checked traps (`cave: runtime error: ...`) and stack overflow
  from unbounded recursion are not counted.

Mutations are token edits (`--mode tokens`: delete, duplicate, replace,
insert, swap) or line edits inside function bodies (`--mode lines`: swap,
duplicate, delete, move a line). Line edits keep more mutants well typed,
so they reach the borrow checker, the backend and the runtime more often.

Every finding is written to OUT/KIND-HASH.cave with the compiler output in
a trailing comment. Runs are reproducible from --seed. Mutants run in a
scratch directory under OUT with an empty environment, no stdin, and a
10-second limit; programs from the corpus that use the network listen on
loopback only.

Example:
    python3 tools/fuzz/mutate_fuzz.py --cave target/release/cave \\
        --n 5000 --seed 1 --mode lines --san --out /tmp/cave-fuzz
"""
import argparse, codecs, hashlib, multiprocessing as mp, os, random, re, subprocess, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
TOK = re.compile(r'"(?:[^"\\\n]|\\.)*"|\'(?:[^\'\\\n]|\\.)*\'|[A-Za-z_][A-Za-z0-9_]*'
                 r'|[0-9][0-9_.a-fA-Fx]*|::|->|=>|\.\.|&&|\|\||[=!<>+\-*/%]=|\s+|.', re.S)
EXTRA = ['&', '&mut', '*', '?', '[', ']', '{', '}', '(', ')', ',', 'return', 'match', 'let',
         'var', 'fn', 'if', 'else', 'while', 'for', 'in', 'break', 'continue', 'struct', 'enum',
         'use', '0', '-1', '2147483648', '9223372036854775807', '""', 'seq_new()', 'len', '\n',
         ':', ';', '<', '>', '<i32>', '_', 'as', 'pub', 'extern']


def build_corpus():
    """Programs from the repository: examples, std, benchmarks, and the
    programs embedded as string literals in the end-to-end tests."""
    corpus = []
    for d in ['docs/ai/examples', 'std', 'bench/cases', 'examples']:
        p = os.path.join(ROOT, d)
        for f in sorted(os.listdir(p)) if os.path.isdir(p) else []:
            if f.endswith('.cave'):
                corpus.append(open(os.path.join(p, f), encoding='utf-8', errors='surrogateescape').read())
    e2e = open(os.path.join(ROOT, 'crates/cave-cli/tests/e2e.rs'), encoding='utf-8').read()
    for m in re.finditer(r'r(#+)"(.*?)"\1', e2e, re.S):
        if 'fn main' in m.group(2) and len(m.group(2)) < 20000:
            corpus.append(m.group(2))
    for m in re.finditer(r'(?<![r#\w])"((?:[^"\\]|\\.)*)"', e2e, re.S):
        t = m.group(1)
        if 'fn main' in t and len(t) < 20000:
            try:
                corpus.append(codecs.decode(t.replace('\\\n', '').encode(),
                                            'unicode_escape').decode('latin-1'))
            except Exception:
                pass
    return corpus


def mutate_tokens(rng, src, pool):
    toks = TOK.findall(src)
    idx = [i for i, t in enumerate(toks) if not t.isspace()]
    if not idx:
        return src
    for _ in range(rng.randint(1, 3)):
        i = rng.choice(idx)
        op = rng.randrange(5)
        if op == 0:
            toks[i] = ''
        elif op == 1:
            toks[i] = toks[i] + ' ' + toks[i]
        elif op == 2:
            toks[i] = rng.choice(pool)
        elif op == 3:
            toks[i] = toks[i] + ' ' + rng.choice(EXTRA)
        else:
            j = rng.choice(idx)
            toks[i], toks[j] = toks[j], toks[i]
    return ''.join(toks)


def mutate_lines(rng, src):
    lines = src.split('\n')
    body = [i for i, l in enumerate(lines)
            if l.startswith('    ') and l.strip() and not l.strip().startswith('//')]
    if len(body) < 2:
        return src
    for _ in range(rng.randint(1, 2)):
        op = rng.randrange(4)
        i, j = rng.choice(body), rng.choice(body)
        if op == 0:
            lines[i], lines[j] = lines[j], lines[i]
        elif op == 1:
            lines.insert(j, lines[i])
        elif op == 2:
            lines[i] = ''
        elif i + 1 < len(lines):
            lines[i], lines[i + 1] = lines[i + 1], lines[i]
    return '\n'.join(lines)


G = {}


def init(args, corpus, pool):
    G.update(args=args, corpus=corpus, pool=pool)


def work(k):
    a, corpus = G['args'], G['corpus']
    rng = random.Random(a.seed * 1000003 + k)
    seed_src = rng.choice(corpus)
    src = mutate_lines(rng, seed_src) if a.mode == 'lines' else mutate_tokens(rng, seed_src, G['pool'])
    d = os.path.join(a.out, 'work', str(os.getpid()))
    os.makedirs(d, exist_ok=True)
    p = os.path.join(d, 'prog.cave')
    open(p, 'w', encoding='utf-8', errors='surrogateescape').write(src)
    try:
        r = subprocess.run([a.cave, 'check', p], capture_output=True, timeout=20)
    except subprocess.TimeoutExpired:
        return 'timeout-check', src
    err = r.stderr.decode('latin-1')
    if 'panicked' in err or r.returncode not in (0, 1):
        return 'crash-check', src + '\n/* ' + err[-800:] + ' */'
    if r.returncode != 0 or 'fn main' not in src:
        return 'ok', None
    try:
        b = subprocess.run([a.cave, 'build', p, '-o', os.path.join(d, 'a.out')],
                           capture_output=True, timeout=120)
    except subprocess.TimeoutExpired:
        return 'timeout-build', src
    be = b.stderr.decode('latin-1')
    if 'an `extern "C"` symbol was not found' in be:
        return 'ok-extern-link', None
    if b.returncode != 0 or 'panicked' in be:
        return 'build-failed-after-check', src + '\n/* ' + be[-1500:] + ' */'
    if not a.san or 'unsafe' in src or 'extern' in src:
        return 'ok-built', None
    exe = os.path.join(d, 'san.out')
    b = subprocess.run([a.cave, 'build', p, '-o', exe, '--copt', '-fsanitize=address,undefined',
                        '--copt', '-fno-sanitize-recover=all'], capture_output=True, timeout=180)
    if b.returncode != 0:
        return 'san-build-failed', src + '\n/* ' + b.stderr.decode('latin-1')[-800:] + ' */'
    try:
        r = subprocess.run([exe], cwd=d, stdin=subprocess.DEVNULL, capture_output=True, timeout=10,
                           env={'ASAN_OPTIONS': 'detect_leaks=1', 'PATH': '/usr/bin:/bin'})
    except subprocess.TimeoutExpired:
        return 'ok-san-timeout', None
    e2 = r.stderr.decode('latin-1')
    rest = '\n'.join(l for l in e2.split('\n') if not l.startswith('cave: runtime error:'))
    if 'stack-overflow' in rest:
        return 'ok-san-stack-overflow', None
    if 'Sanitizer' in rest or 'runtime error:' in rest:
        return 'SANITIZER', src + '\n/* ' + e2[-2500:] + ' */'
    return 'ok-san-clean', None


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--cave', required=True, help='the cave binary to test')
    ap.add_argument('--n', type=int, default=1000, help='number of mutants')
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--mode', choices=['tokens', 'lines'], default='tokens')
    ap.add_argument('--san', action='store_true', help='build and run mutants under ASan+UBSan')
    ap.add_argument('--out', required=True, help='directory for findings and scratch files')
    ap.add_argument('--workers', type=int, default=max(1, (os.cpu_count() or 2) // 2))
    a = ap.parse_args()
    a.cave = os.path.abspath(a.cave)
    a.out = os.path.abspath(a.out)
    os.makedirs(a.out, exist_ok=True)
    corpus = build_corpus()
    pool = [t for c in corpus for t in TOK.findall(c) if not t.isspace()]
    counts = {}
    with mp.Pool(a.workers, initializer=init, initargs=(a, corpus, pool)) as workers:
        for kind, src in workers.imap_unordered(work, range(a.n), chunksize=4):
            counts[kind] = counts.get(kind, 0) + 1
            if src is not None:
                h = hashlib.md5(src.encode('utf-8', 'surrogateescape')).hexdigest()[:10]
                with open(os.path.join(a.out, '%s-%s.cave' % (kind, h)), 'w', encoding='utf-8', errors='surrogateescape') as f:
                    f.write('// ' + kind + '\n' + src)
    print('corpus: %d programs; %s' % (len(corpus), dict(sorted(counts.items()))))
    bad = sum(v for k, v in counts.items() if not k.startswith('ok'))
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
