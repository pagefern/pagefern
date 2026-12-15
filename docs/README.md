# Project website

This folder is the GitHub Pages site, built with Jekyll by
`.github/workflows/pages.yml`. It rebuilds on every push to `main` that
touches `docs/`, and after every published release, so the download links and
version always match the newest release.

## One-time setup

In the repository's Settings > Pages, set Source to "GitHub Actions". The
site is then served at https://ysaakpr.github.io/pdfeditor/. If it moves to
another address, change `url` and `baseurl` in `_config.yml` and
`PRODUCT_HOMEPAGE` in `packaging/product.env`.

## When a feature lands

All feature text comes from `_data/features.yml`: the home page highlights,
the features page, the "Coming soon" list and the search-engine data. With
each change that adds or finishes a feature:

1. Add an item to the right group, or move a "Coming soon" item into it.
2. Set `status: available` only once the feature works in the released code.
3. Write one or two plain sentences on what it does for the person using it.
4. Set `highlight: true` for the few most important ones (keep about eight).
5. Optionally set `since:` to the first release that has it.

Planned work goes in the "Coming soon" group with `status: coming-soon`. Keep
the wording factual and describe what this app does, not what other products
lack. Questions and answers live in `_data/faq.yml`; download file patterns
in `_data/downloads.yml` (change them only if release file names change).

## Previewing locally

    cd docs
    bundle install
    bundle exec jekyll serve --baseurl /pdfeditor

Then open http://localhost:4000/pdfeditor/.
