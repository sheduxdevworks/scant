// Builds the documentation site from the Markdown in docs/ and a few root files.
// Usage: node site/build.mjs OUT_DIR   (needs the "marked" package)
import { marked } from "marked";
import fs from "node:fs";
import path from "node:path";

const OUT = process.argv[2] || "_site";
const REPO = "https://github.com/sheduxdevworks/scant";
const BT = String.fromCharCode(96);
const FENCE = new RegExp(BT.repeat(3) + "[\\s\\S]*?" + BT.repeat(3), "g");
const TICKS = new RegExp(BT, "g");

// Sidebar. file is relative to the repo root.
const NAV = [
  { group: "Getting started", pages: [
    { slug: "index", title: "Introduction", file: "docs/README.md" },
    { slug: "install", title: "Install", file: "docs/install.md" },
    { slug: "usage", title: "Usage and flags", file: "docs/usage.md" },
  ]},
  { group: "Guides", pages: [
    { slug: "agents", title: "Use with AI agents", file: "docs/agents.md" },
    { slug: "structure", title: "Code structure and MCP", file: "docs/structure.md" },
    { slug: "cache", title: "Automatic cache", file: "docs/cache.md" },
    { slug: "index-and-daemon", title: "Index and daemon", file: "docs/index-and-daemon.md" },
    { slug: "updates", title: "Updates", file: "docs/updates.md" },
  ]},
  { group: "Reference", pages: [
    { slug: "how-it-works", title: "How it works", file: "docs/how-it-works.md" },
    { slug: "platforms", title: "Platforms", file: "docs/platforms.md" },
    { slug: "faq", title: "FAQ", file: "docs/faq.md" },
  ]},
  { group: "Performance", pages: [
    { slug: "benchmarks", title: "Benchmarks", file: "docs/benchmarks.md" },
    { slug: "comparison", title: "Compared with other tools", file: "docs/comparison.md" },
    { slug: "comparison-bench", title: "Benchmark against other tools", file: "docs/comparison-bench.md" },
  ]},
  { group: "Project", pages: [
    { slug: "design", title: "Design notes", file: "docs/design.md" },
    { slug: "changelog", title: "Changelog", file: "CHANGELOG.md" },
    { slug: "releasing", title: "Releasing", file: "docs/releasing.md" },
    { slug: "contributing", title: "Contributing", file: ".github/CONTRIBUTING.md" },
    { slug: "security", title: "Security policy", file: ".github/SECURITY.md" },
  ]},
];
const pages = NAV.flatMap((g) => g.pages.map((p) => ({ ...p, group: g.group })));
const bySource = new Map(pages.map((p) => [path.basename(p.file), p]));

const esc = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
const slugify = (s) => s.toLowerCase().replace(/<[^>]+>/g, "").replace(/[^\w\s-]/g, "").trim().replace(/\s+/g, "-");

function render(md) {
  const toc = [];
  const renderer = new marked.Renderer();
  renderer.heading = function ({ tokens, depth }) {
    const text = this.parser.parseInline(tokens);
    const id = slugify(text);
    if (depth === 2 || depth === 3) toc.push({ depth, id, text: text.replace(/<[^>]+>/g, "") });
    if (depth === 1) return "<h1>" + text + "</h1>\n";
    return "<h" + depth + ' id="' + id + '"><a class="anchor" href="#' + id + '">#</a>' + text + "</h" + depth + ">\n";
  };
  renderer.code = ({ text, lang }) =>
    '<div class="code"><button class="copy-code" aria-label="Copy code">Copy</button><pre><code class="language-' + (lang || "text") + '">' + esc(text) + "</code></pre></div>\n";
  renderer.link = function ({ href, title, tokens }) {
    const inner = this.parser.parseInline(tokens);
    let url = href;
    const m = /^(?:\.{0,2}\/)*(?:docs\/|\.github\/)?([\w-]+\.md)(#.*)?$/i.exec(href);
    if (m && bySource.has(m[1])) url = bySource.get(m[1]).slug + ".html" + (m[2] || "");
    else if (/^(?:\.\.\/)?(?:docs\/)?(?:src|bench|scripts|skill|site)\//.test(href)) url = REPO + "/blob/master/" + href.replace(/^(\.\.\/)?(docs\/)?/, "");
    else if (/^(?:\.\.\/)?[A-Z]+\.md$/.test(href)) url = REPO + "/blob/master/" + href.replace(/^\.\.\//, "");
    const ext = /^https?:/.test(url) ? ' rel="noopener"' : "";
    return '<a href="' + url + '"' + (title ? ' title="' + title + '"' : "") + ext + ">" + inner + "</a>";
  };
  renderer.table = function (token) {
    const head = token.header.map((c, i) => "<th" + (token.align[i] ? ' style="text-align:' + token.align[i] + '"' : "") + ">" + this.parser.parseInline(c.tokens) + "</th>").join("");
    const rows = token.rows.map((r) => "<tr>" + r.map((c) => "<td>" + this.parser.parseInline(c.tokens) + "</td>").join("") + "</tr>").join("");
    return '<div class="table-wrap"><table><thead><tr>' + head + "</tr></thead><tbody>" + rows + "</tbody></table></div>\n";
  };
  return { html: marked.parse(md, { renderer, gfm: true }), toc };
}

const SHELL = fs.readFileSync(new URL("./template.html", import.meta.url), "utf8");
fs.mkdirSync(path.join(OUT, "docs"), { recursive: true });
const search = [];

pages.forEach((p, i) => {
  const src = fs.readFileSync(p.file, "utf8");
  const { html, toc } = render(src);
  const title = (/^#\s+(.+)$/m.exec(src) || [null, p.title])[1].replace(TICKS, "");
  const prev = pages[i - 1], next = pages[i + 1];
  const sidebar = NAV.map((g) =>
    '<div class="nav-group"><div class="nav-title">' + g.group + "</div>" +
    g.pages.map((q) => '<a href="' + q.slug + '.html"' + (q.slug === p.slug ? ' class="active" aria-current="page"' : "") + ">" + q.title + "</a>").join("") + "</div>"
  ).join("");
  const tocHtml = toc.length
    ? '<div class="toc-title">On this page</div>' + toc.map((t) => '<a class="d' + t.depth + '" href="#' + t.id + '">' + esc(t.text) + "</a>").join("")
    : "";
  const pager =
    '<nav class="pager">' +
    (prev ? '<a class="prev" href="' + prev.slug + '.html"><span>Previous</span>' + prev.title + "</a>" : "<span></span>") +
    (next ? '<a class="next" href="' + next.slug + '.html"><span>Next</span>' + next.title + "</a>" : "<span></span>") +
    "</nav>";
  const out = SHELL
    .replaceAll("{{TITLE}}", esc(title))
    .replaceAll("{{GROUP}}", p.group)
    .replace("{{SIDEBAR}}", () => sidebar)
    .replace("{{TOC}}", () => tocHtml)
    .replace("{{CONTENT}}", () => html + pager)
    .replaceAll("{{EDIT}}", REPO + "/blob/master/" + p.file)
    .replaceAll("{{SLUG}}", p.slug);
  fs.writeFileSync(path.join(OUT, "docs", p.slug + ".html"), out);
  const plain = src.replace(FENCE, " ").replace(/[#*_>|\[\]()-]/g, " ").replace(TICKS, "").replace(/\s+/g, " ");
  search.push({ u: p.slug + ".html", t: p.title, g: p.group, x: plain.slice(0, 5000) });
  toc.forEach((t) => search.push({ u: p.slug + ".html#" + t.id, t: t.text, g: p.title, x: "" }));
});
fs.writeFileSync(path.join(OUT, "docs", "search.json"), JSON.stringify(search));
console.log("built", pages.length, "pages");
