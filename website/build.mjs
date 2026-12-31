// Assembles the public website in website/_site: the homepage and the guides from docs/.
// Fails on a dead local link, image or section, and on an unpaired contributors marker.
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import GithubSlugger from "github-slugger";
import { Marked } from "marked";
import { parse } from "yaml";
import { check } from "./compatibility.mjs";
import { groups } from "./guides.mjs";

const site = dirname(fileURLToPath(import.meta.url));
const root = join(site, "..");
const out = join(site, "_site");
const source = "https://github.com/cedricziel/stube/blob/main/";
const errors = [];
const read = (path) => readFileSync(join(root, path), "utf8");
const copy = (from, to) => cpSync(join(root, from), join(out, to), { recursive: true });
const write = (path, html) => {
  mkdirSync(dirname(join(out, path)), { recursive: true });
  writeFileSync(join(out, path), html);
};
const escape = (text) => text.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll('"', "&quot;");

const marked = new Marked({
  renderer: {
    heading({ tokens, depth, id }) {
      return `<h${depth} id="${id}">${this.parser.parseInline(tokens)}</h${depth}>\n`;
    },
  },
});

function load(path) {
  const [, header = "", text] = read(path).match(/^(?:---\n([^]*?\n)---\n)?([^]*)$/);
  const tokens = marked.lexer(text);
  const slugger = new GithubSlugger();
  const plain = (list) => list.map((t) => (t.tokens ? plain(t.tokens) : (t.text ?? ""))).join("");
  for (const token of tokens) {
    if (token.type === "heading") token.id = slugger.slug((token.plain = plain(token.tokens)));
  }
  return { meta: parse(header) ?? {}, tokens, ids: new Set(tokens.map((t) => t.id).filter(Boolean)) };
}

function visible(src, tokens) {
  let hidden = false;
  const kept = tokens.filter((token) => {
    const marker = token.type === "html" && token.raw.match(/^<!-- (\/?)contributors -->\s*$/);
    if (marker) {
      if (hidden === !marker[1]) errors.push(`docs/${src}: unpaired ${token.raw.trim()}`);
      hidden = !marker[1];
    } else if (token.raw.includes("contributors -->") && token.type !== "code") {
      errors.push(`docs/${src}: put each contributors marker on its own line, outside lists and between blank lines`);
    }
    return !marker && !hidden && token.depth !== 1;
  });
  if (hidden) errors.push(`docs/${src}: unclosed <!-- contributors -->`);
  return kept;
}

const guides = groups.flatMap((group) => (group.guides = group.guides.map((src) => ({ src, lang: group.lang ?? "en" }))));
// The words around a guide, in its language. Header and footer are the English homepage's.
const words = {
  en: { skip: "Skip to content", guides: "Guides", contents: "On this page", suggest: "Suggest a change to this guide" },
  de: { skip: "Zum Inhalt springen", guides: "Anleitungen", contents: "Auf dieser Seite", suggest: "Änderung an dieser Anleitung vorschlagen" },
};
for (const guide of guides) {
  Object.assign(guide, load(`docs/${guide.src}`));
  const { title, description, slug } = guide.meta;
  if (!description || !slug) errors.push(`docs/${guide.src}: front matter needs a description and a slug`);
  if (guides.some((other) => other !== guide && other.slug === slug)) errors.push(`docs/${guide.src}: slug "${slug}" is taken`);
  Object.assign(guide, { slug, summary: description ?? "" });
  guide.title = title ?? guide.tokens.find((t) => t.depth === 1).plain;
  guide.shown = visible(guide.src, guide.tokens);
  guide.shownIds = new Set(guide.shown.map((t) => t.id).filter(Boolean));
}

// Links between published guides stay on the site; everything else in the repository opens on GitHub.
function resolve(guide, attribute, url) {
  if (/^[a-z]+:/i.test(url)) return url;
  const [path, hash] = url.split("#");
  const target = path ? posix.normalize(posix.join("docs", posix.dirname(guide.src), path)) : `docs/${guide.src}`;
  if (!existsSync(join(root, target))) {
    errors.push(`docs/${guide.src}: missing ${url}`);
    return url;
  }
  if (target === "docs/compatibility.md") return "../../compatibility/";
  if (attribute === "src") {
    const image = target.replace(/^docs\//, "docs/media/");
    copy(target, image);
    return `../../${image}`;
  }
  if (hash && target.endsWith(".md") && !load(target).ids.has(hash)) errors.push(`docs/${guide.src}: missing section ${url}`);
  const page = guides.find((g) => `docs/${g.src}` === target);
  const anchor = hash ? `#${hash}` : "";
  if (!page || (hash && !page.shownIds.has(hash))) return source + target + anchor;
  return page === guide && hash ? anchor : `../${page.slug}/${anchor}`;
}

const home = readFileSync(join(site, "index.html"), "utf8");
const part = (tag, up) =>
  home.match(new RegExp(`<${tag}[^]*?</${tag}>`))[0].replace(/(href|src)="(?!https?:)([^"]*)"/g, (_, a, url) => `${a}="${up}${url}"`);
const page = ({ title, summary, up, body, lang = "en" }) => {
  const shared = (tag) => (lang === "en" ? part(tag, up) : part(tag, up).replace(`<${tag}`, `<${tag} lang="en"`));
  return `<!doctype html>
<html lang="${lang}">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>${escape(title)} · Stube</title>
    <meta name="description" content="${escape(summary)}" />
    <link rel="icon" href="${up}images/stube.svg" type="image/svg+xml" />
    <link rel="stylesheet" href="${up}tokens/fonts.css" />
    <link rel="stylesheet" href="${up}tokens/tokens.css" />
    <link rel="stylesheet" href="${up}style.css" />
  </head>
  <body>
    <a class="skip" href="#main">${words[lang].skip}</a>
    ${shared("header")}
    ${body}
    ${shared("footer")}
  </body>
</html>
`;
};

check();
rmSync(out, { recursive: true, force: true });
mkdirSync(out);
for (const file of ["index.html", "style.css"]) copy(`website/${file}`, file);
for (const file of ["tokens.css", "fonts.css"]) copy(`web/packages/tokens/dist/${file}`, `tokens/${file}`);
for (const file of readdirSync(join(root, "web/packages/tokens/fonts"))) {
  if (/\.woff2$|^OFL/.test(file)) copy(`web/packages/tokens/fonts/${file}`, `fonts/${file}`);
}
copy("docs/design/stube-mark-candidate.svg", "images/stube.svg");
copy("docs/calendar/month.png", "images/calendar.png");
copy("docs/contacts/contact.png", "images/contacts.png");

copy("website/filter.js", "compatibility/filter.js");
const matrix = load("docs/compatibility.md");
const controls = `<div id="filters" hidden>
  <label>Search <input type="search" placeholder="App or protocol" /></label>
  <label>Status <select><option value="">All statuses</option></select></label>
  <button type="button">Clear</button>
  <span role="status"></span>
</div>`;
const [intro, ...sections] = marked.parser(matrix.tokens)
  .replace('href="roadmap.md"', 'href="../docs/roadmap/"')
  .split(/(?=<h2 )/);
const content = intro + controls + sections.map(html => `<section>${html}</section>`).join("");
write("compatibility/index.html", page({
  title: "Compatibility",
  summary: "Check client tests and protocol support before moving your data to Stube.",
  up: "../",
  body: `<main id="main" class="wrap guides prose matrix">${content}</main><script src="filter.js"></script>`,
}));

const list = (up, current) =>
  groups
    .map(({ title, guides, lang }) => {
      // On a page in another language, the groups without one of their own are still English.
      const marked = lang ?? (current && current.lang !== "en" ? "en" : undefined);
      const items = guides.map((g) => {
        const here = g === current ? ' aria-current="page"' : "";
        const summary = current ? "" : `<p>${escape(g.summary)}</p>`;
        return `<li><a href="${up}${g.slug}/"${here}>${escape(g.title)}</a>${summary}</li>`;
      });
      return `<section${marked ? ` lang="${marked}"` : ""}><h2>${title}</h2><ul>${items.join("")}</ul></section>`;
    })
    .join("");

write("docs/index.html", page({
  title: "Guides",
  summary: "Set up Stube and use its files, photos, calendar, contacts and tasks.",
  up: "../",
  body: `<main id="main" class="wrap guides"><h1>Guides</h1>
    <p class="lead">These guides follow the latest development version, so your server or app may not have everything they describe yet.</p>
    <div class="guide-list">${list("", null)}</div></main>`,
}));

for (const guide of guides) {
  const html = marked
    .parser(guide.shown)
    .replace(/(<(?:a|img)\b[^>]*?\b)(href|src)="([^"]*)"/g, (_, before, attribute, url) => `${before}${attribute}="${resolve(guide, attribute, url)}"`)
    .replaceAll("<img ", '<img loading="lazy" ');
  const sections = guide.shown.filter((t) => t.type === "heading" && t.depth === 2);
  const say = words[guide.lang];
  const contents = sections.length < 3 ? "" : `<details class="contents"><summary>${say.contents}</summary><ul>${sections
    .map((t) => `<li><a href="#${t.id}">${escape(t.plain)}</a></li>`)
    .join("")}</ul></details>`;
  write(`docs/${guide.slug}/index.html`, page({
    ...guide,
    up: "../../",
    body: `<div class="wrap reader"><main id="main" class="prose"><p class="crumb"><a href="../">${say.guides}</a></p>
    <h1>${escape(guide.title)}</h1>${contents}${html}
    <p class="crumb"><a href="${source}docs/${guide.src}">${say.suggest}</a></p></main>
    <nav class="sidebar" aria-label="${say.guides}">${list("../", guide)}</nav></div>`,
  }));
}

// Every local link in the finished site must lead somewhere.
const pages = ["index.html", "compatibility/index.html", "docs/index.html", ...guides.map((g) => `docs/${g.slug}/index.html`)];
const built = Object.fromEntries(pages.map((path) => [path, readFileSync(join(out, path), "utf8")]));
for (const [path, html] of Object.entries(built)) {
  for (const [, url] of html.matchAll(/<[^>]*?\b(?:href|src)="([^"]*)"/g)) {
    if (/^[a-z]+:/i.test(url)) continue;
    const [file, hash] = url.split("#");
    let target = file ? posix.normalize(posix.join(posix.dirname(path), file)) : path;
    if (target.endsWith("/")) target += "index.html";
    target = target.replace(/^\.\//, "");
    if (!existsSync(join(out, target))) errors.push(`${path}: dead link ${url}`);
    else if (hash && !built[target]?.includes(`id="${hash}"`)) errors.push(`${path}: no section for ${url}`);
  }
}
if (errors.length) {
  console.error([...new Set(errors)].join("\n"));
  process.exit(1);
}
console.log(`Built the homepage, compatibility matrix and ${guides.length} guides in website/_site`);
