# Project website

This folder is the GitHub Pages site, built with Jekyll by
`.github/workflows/pages.yml`. It rebuilds on every push to `main` that
touches `docs/`, and after every published release, so the download links and
version always match the newest release.

## One-time setup

In the repository's Settings > Pages, set Source to "GitHub Actions". The
site is then served at https://pagefern.github.io/pagefern/. If it moves to
another address, change `url` and `baseurl` in `_config.yml` and
`PRODUCT_HOMEPAGE` in `packaging/product.env`.

## Donation link

The Buy Me a Coffee username (`ysaakpr`) is `buymeacoffee` in `_config.yml`,
and the same name is in the README's donation links and in
`.github/FUNDING.yml` (which shows GitHub's Sponsor button). The site shows its
donation links (header, footer, the home page's AI section and Buy Me a
Coffee's floating widget at the bottom right, in `_includes/bmc-widget.html`)
whenever `buymeacoffee` is set; leave it empty to hide them. The README's
coffee button is Buy Me a Coffee's button image, because GitHub doesn't run
scripts in a README. To change the username everywhere at once, from the
repository root (macOS sed shown; on Linux drop the `''`):

    grep -rl ysaakpr README.md docs/_config.yml .github/FUNDING.yml \
      | xargs sed -i '' 's/ysaakpr/new-name/g'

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
    bundle exec jekyll serve --baseurl /pagefern

Then open http://localhost:4000/pagefern/.
