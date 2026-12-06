# site

Source of the documentation site at https://sheduxdevworks.github.io/scant.

* `index.html` is the landing page.
* `build.mjs` renders the Markdown in `docs/` and a few files from `.github/` into HTML pages, using `template.html`.
* The Pages workflow (`.github/workflows/pages.yml`) builds and deploys it on every push to master that touches the docs.

Build it locally:

```sh
npm install --prefix site
node site/build.mjs _site
cp site/index.html _site/
```
