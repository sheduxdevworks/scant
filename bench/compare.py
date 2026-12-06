#!/usr/bin/env python3
"""Compare scant with other code search tools on one corpus.

Usage: python3 bench/compare.py CORPUS [--runs N] [--timeout S] [--out DIR] [--tools a,b,c]

Tool binaries are found on PATH, or through environment variables
(TGREP, FGR, FRG, IX, HYPERGREP). Tools that are not found are skipped.
Every tool gets the same patterns and runs inside CORPUS. Index folders created
by a tool are removed afterwards. A step that exceeds the timeout is recorded
as a timeout instead of a number.
"""
import json, os, shutil, statistics, subprocess, sys, time

QUERIES = [
    ("literal, common", "async fn", False),
    ("literal, rare", "RUSTSEC", False),
    ("literal, phrase", "tokio::spawn", False),
    ("literal, three words", "impl Drop for", False),
    ("literal, no match", "zzqqxxnothing", False),
    ("regex", r"fn \w+_header\(", True),
]

def which(env, name):
    return os.environ.get(env) or shutil.which(name)

def tools():
    t = {}
    if which("RG", "rg"):
        t["ripgrep"] = dict(search=lambda p, rx: [which("RG", "rg"), "-n", p, "."])
    s = which("SCANT", "scant")
    if s:
        t["scant (no index)"] = dict(search=lambda p, rx: [s, "--no-index", p, "."])
        t["scant (daemon)"] = dict(prepare=[[s, "--build-index=."], [s, "--daemon=."]], cleanup=[[s, "--daemon-stop=."]],
                                    dirs=[".scant"], search=lambda p, rx: [s, p, "."])
    g = which("TGREP", "tgrep")
    if g:
        t["tgrep (Microsoft)"] = dict(prepare=[[g, "index", "."]], dirs=[".tgrep"], search=lambda p, rx: [g, p, "."])
    f = which("FGR", "fgr")
    if f:
        t["fast-grep (fgr)"] = dict(prepare=[[f, "index", "."]], dirs=[".fgr"], search=lambda p, rx: [f, p, "."])
    r = which("FRG", "frg")
    if r:
        t["fastripgrep (frg)"] = dict(prepare=[[r, "index"]], dirs=[".frg"], search=lambda p, rx: [r, "search", p, "."])
    h = which("HYPERGREP", "hypergrep")
    if h:
        t["hypergrep"] = dict(dirs=[".hypergrep"], search=lambda p, rx: [h, p, "."])
    i = which("IX", "ix")
    if i:
        t["ix (no shard)"] = dict(search=lambda p, rx: [i] + (["-r"] if rx else []) + [p, "."])
    return t

def du(path):
    total = 0
    for root, _, files in os.walk(path):
        for f in files:
            try: total += os.path.getsize(os.path.join(root, f))
            except OSError: pass
    return total

def run(cmd, cwd, timeout):
    t = time.perf_counter()
    try:
        p = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=timeout)
        return (time.perf_counter() - t) * 1000, len(p.stdout), p.returncode
    except subprocess.TimeoutExpired:
        return None, 0, None

def main():
    a = sys.argv[1:]
    corpus = os.path.abspath(a[0])
    runs = int(a[a.index("--runs") + 1]) if "--runs" in a else 5
    timeout = int(a[a.index("--timeout") + 1]) if "--timeout" in a else 300
    out = a[a.index("--out") + 1] if "--out" in a else "bench/results-compare"
    only = a[a.index("--tools") + 1].split(",") if "--tools" in a else None
    os.makedirs(out, exist_ok=True)
    rows, builds = [], {}
    for name, spec in tools().items():
        if only and not any(o in name for o in only):
            continue
        print("==", name, flush=True)
        ok = True
        t0 = time.perf_counter()
        for cmd in spec.get("prepare", []):
            ms, _, code = run(cmd, corpus, timeout)
            if ms is None or code not in (0, None):
                ok = False
                builds[name] = {"build_s": None, "index_mb": None, "note": "timeout" if ms is None else f"exit {code}"}
                print("   prepare failed", cmd[1:3], builds[name]["note"], flush=True)
                break
        if not ok:
            for d in spec.get("cleanup", []): run(d, corpus, 30)
            for d in spec.get("dirs", []): shutil.rmtree(os.path.join(corpus, d), ignore_errors=True)
            continue
        if spec.get("prepare"):
            builds[name] = {"build_s": round(time.perf_counter() - t0, 1),
                            "index_mb": round(sum(du(os.path.join(corpus, d)) for d in spec.get("dirs", [])) / 1e6, 1), "note": ""}
        try:
            for label, pat, rx in QUERIES:
                cmd = spec["search"](pat, rx)
                first, _, _ = run(cmd, corpus, timeout)  # warm up
                if first is None:
                    rows.append({"query": label, "pattern": pat, "tool": name, "ms": None, "tokens": None})
                    print(f"   {label:22} timeout", flush=True)
                    continue
                times, size = [], 0
                for _ in range(runs):
                    ms, size, _ = run(cmd, corpus, timeout)
                    if ms is None: break
                    times.append(ms)
                if times:
                    rows.append({"query": label, "pattern": pat, "tool": name, "ms": round(statistics.median(times), 1), "tokens": size // 4})
                    print(f"   {label:22} {statistics.median(times):9.1f} ms {size // 4:9} tok", flush=True)
        finally:
            for d in spec.get("cleanup", []): run(d, corpus, 30)
            for d in spec.get("dirs", []): shutil.rmtree(os.path.join(corpus, d), ignore_errors=True)
    files = sum(len(f) for _, _, f in os.walk(corpus))
    src_mb = round(du(corpus) / 1e6, 1)
    with open(os.path.join(out, os.path.basename(corpus) + ".json"), "w") as f:
        json.dump({"corpus": os.path.basename(corpus), "files": files, "source_mb": src_mb, "runs": runs, "builds": builds, "rows": rows}, f, indent=2)

if __name__ == "__main__":
    main()
