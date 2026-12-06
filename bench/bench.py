#!/usr/bin/env python3
"""Reproducible benchmark. Usage: python3 bench/bench.py CORPUS_DIR [--runs N] [--out DIR]

Compares ripgrep, GNU grep, scant without an index, and scant with the daemon.
Times are medians of N warm runs. Output size is the full stdout in bytes, and
tokens are estimated as bytes / 4. rg and grep print every match, scant caps
its output by design. Both numbers are reported so the trade is visible.
"""
import json, os, shutil, statistics, subprocess, sys, time

QUERIES = [
    ("literal, common", "async fn"),
    ("literal, rare", "RUSTSEC"),
    ("literal, phrase", "tokio::spawn"),
    ("literal, three words", "impl Drop for"),
    ("literal, no match", "zzqqxxnothing"),
    ("regex", r"fn \w+_header\("),
]

def run(cmd, cwd):
    t = time.perf_counter()
    p = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    return (time.perf_counter() - t) * 1000, len(p.stdout)

def median_run(cmd, cwd, runs):
    run(cmd, cwd)  # warm the page cache
    times, size = [], 0
    for _ in range(runs):
        ms, size = run(cmd, cwd)
        times.append(ms)
    return statistics.median(times), size

def main():
    args = sys.argv[1:]
    corpus = os.path.abspath(args[0])
    runs = int(args[args.index("--runs") + 1]) if "--runs" in args else 7
    out = args[args.index("--out") + 1] if "--out" in args else "bench/results"
    os.makedirs(out, exist_ok=True)
    scant = shutil.which("scant")
    tools = []
    if shutil.which("rg"): tools.append(("ripgrep", lambda q: ["rg", "-n", q, "."], runs))
    if shutil.which("grep"): tools.append(("grep -r", lambda q: ["grep", "-rnE", q, "."], max(3, runs // 2)))
    if scant: tools.append(("scant (no index)", lambda q: [scant, "--no-index", q, "."], runs))
    rows = []
    if scant:
        subprocess.run([scant, "--build-index=."], cwd=corpus, stdout=subprocess.DEVNULL)
        subprocess.run([scant, "--daemon=."], cwd=corpus, stdout=subprocess.DEVNULL)
        tools.append(("scant (daemon)", lambda q: [scant, q, "."], runs))
    try:
        for label, q in QUERIES:
            for name, mk, n in tools:
                ms, size = median_run(mk(q), corpus, n)
                rows.append({"query": label, "pattern": q, "tool": name, "ms": round(ms, 1), "bytes": size, "tokens": size // 4})
                print(f"{label:24} {name:18} {ms:9.1f} ms {size // 4:9} tok", flush=True)
    finally:
        if scant:
            subprocess.run([scant, "--daemon-stop=."], cwd=corpus, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            shutil.rmtree(os.path.join(corpus, ".scant"), ignore_errors=True)
    files = sum(len(f) for _, _, f in os.walk(corpus))
    meta = {"corpus": os.path.basename(corpus), "files": files, "runs": runs, "rows": rows}
    with open(os.path.join(out, os.path.basename(corpus) + ".json"), "w") as f:
        json.dump(meta, f, indent=2)

if __name__ == "__main__":
    main()
