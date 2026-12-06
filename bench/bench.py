#!/usr/bin/env python3
"""Reproducible benchmark. Usage: python3 bench/bench.py CORPUS_DIR [--runs N] [--out DIR]

Compares ripgrep, GNU grep, scant without an index, scant with its automatic
cache (first run and later runs) and scant with the daemon. Times are medians
of N warm runs, except the cache first run, which is one run per query on an
empty cache after the files are in the page cache. Output size is the full stdout in bytes, and
tokens are estimated as bytes / 4. rg and grep print every match, scant caps
its output by design. Both numbers are reported so the trade is visible.
"""
import json, os, resource, shutil, statistics, subprocess, sys, tempfile, time

QUERIES = [
    ("literal, common", "async fn"),
    ("literal, rare", "RUSTSEC"),
    ("literal, phrase", "tokio::spawn"),
    ("literal, three words", "impl Drop for"),
    ("literal, no match", "zzqqxxnothing"),
    ("regex", r"fn \w+_header\("),
]

def run(cmd, cwd, env=None):
    t = time.perf_counter()
    p = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env)
    return (time.perf_counter() - t) * 1000, len(p.stdout)

def median_run(cmd, cwd, runs, env=None):
    run(cmd, cwd, env)  # warm the page cache
    times, size = [], 0
    for _ in range(runs):
        ms, size = run(cmd, cwd, env)
        times.append(ms)
    return statistics.median(times), size

def du(path):
    return sum(os.path.getsize(os.path.join(d, f)) for d, _, fs in os.walk(path) for f in fs)

def wait_for_builder(cache_dir):
    """A first run starts a background builder. Let it finish before the next timing."""
    for _ in range(600):
        if not any(f == "build.lock" for _, _, fs in os.walk(cache_dir) for f in fs):
            return
        time.sleep(0.1)

def build_cache(scant, corpus, env):
    """Runs the cache builder in the foreground. Returns wall ms and peak RSS in MB."""
    t = time.perf_counter()
    p = subprocess.Popen([scant, "--refresh-cache=" + corpus], cwd=corpus, env=env, stdout=subprocess.DEVNULL)
    _, _, usage = os.wait4(p.pid, 0)
    return round((time.perf_counter() - t) * 1000), round(usage.ru_maxrss / 1024)

def main():
    args = sys.argv[1:]
    corpus = os.path.abspath(args[0])
    runs = int(args[args.index("--runs") + 1]) if "--runs" in args else 7
    out = args[args.index("--out") + 1] if "--out" in args else "bench/results"
    os.makedirs(out, exist_ok=True)
    scant = shutil.which("scant")
    tools = []
    if shutil.which("rg"): tools.append(("ripgrep", lambda q: ["rg", "-n", q, "."], runs, None))
    if shutil.which("grep"): tools.append(("grep -r", lambda q: ["grep", "-rnE", q, "."], max(3, runs // 2), None))
    if scant: tools.append(("scant (no index)", lambda q: [scant, "--no-index", q, "."], runs, None))
    rows = []
    cache_meta = {}
    files = sum(len(f) for _, _, f in os.walk(corpus))
    # The cache is only built on its own for trees above this many files.
    cache_on = scant and files > 20_000
    cache_dir = tempfile.mkdtemp(prefix="scant-bench-cache-")
    if cache_on:
        env = dict(os.environ, SCANT_CACHE_DIR=cache_dir)
        for label, q in QUERIES:
            run([scant, "--no-index", q, "."], corpus)  # page cache warm, no scant cache
            shutil.rmtree(cache_dir, ignore_errors=True)
            ms, size = run([scant, q, "."], corpus, env)
            wait_for_builder(cache_dir)
            rows.append({"query": label, "pattern": q, "tool": "scant (cache, first run)", "ms": round(ms, 1), "bytes": size, "tokens": size // 4})
            print(f"{label:24} {'scant (cache, first run)':18} {ms:9.1f} ms {size // 4:9} tok", flush=True)
        shutil.rmtree(cache_dir, ignore_errors=True)
        build_ms, build_rss = build_cache(scant, corpus, env)
        cache_meta = {"build_ms": build_ms, "build_rss_mb": build_rss, "cache_mb": round(du(cache_dir) / 1e6, 1)}
        print("cache build", cache_meta, flush=True)
        tools.append(("scant (cache)", lambda q: [scant, q, "."], runs, env))

    def measure(tools):
        for label, q in QUERIES:
            for name, mk, n, env in tools:
                ms, size = median_run(mk(q), corpus, n, env)
                rows.append({"query": label, "pattern": q, "tool": name, "ms": round(ms, 1), "bytes": size, "tokens": size // 4})
                print(f"{label:24} {name:18} {ms:9.1f} ms {size // 4:9} tok", flush=True)

    try:
        # Everything without the daemon first: a running daemon answers every search below its root.
        measure(tools)
        if scant:
            subprocess.run([scant, "--build-index=."], cwd=corpus, stdout=subprocess.DEVNULL)
            subprocess.run([scant, "--daemon=."], cwd=corpus, stdout=subprocess.DEVNULL)
            measure([("scant (daemon)", lambda q: [scant, q, "."], runs, None)])
    finally:
        if scant:
            subprocess.run([scant, "--daemon-stop=."], cwd=corpus, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            shutil.rmtree(os.path.join(corpus, ".scant"), ignore_errors=True)
            shutil.rmtree(cache_dir, ignore_errors=True)
    meta = {"corpus": os.path.basename(corpus), "files": files, "runs": runs, "cache": cache_meta, "rows": rows}
    with open(os.path.join(out, os.path.basename(corpus) + ".json"), "w") as f:
        json.dump(meta, f, indent=2)

if __name__ == "__main__":
    main()
