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

The Buy Me a Coffee username (`pagefern`) is `buymeacoffee` in `_config.yml`,
and the same name is in the README's donation links and in
`.github/FUNDING.yml` (which shows GitHub's Sponsor button). The site shows its
donation links (header, footer, the home page's AI section and Buy Me a
Coffee's floating widget at the bottom right, in `_includes/bmc-widget.html`)
whenever `buymeacoffee` is set; leave it empty to hide them. The README's
coffee button is Buy Me a Coffee's button image, because GitHub doesn't run
scripts in a README. To change the username everywhere at once, from the
repository root (macOS sed shown; on Linux drop the `''`):

    sed -i '' -e 's#buymeacoffee.com/pagefern#buymeacoffee.com/new-name#g' \
      -e 's/^buymeacoffee: .*/buymeacoffee: new-name/' \
      -e 's/^buy_me_a_coffee: .*/buy_me_a_coffee: new-name/' \
      README.md docs/_config.yml .github/FUNDING.yml crates/pe-app/src/app/shell.rs

(Only the coffee links change: `pagefern` is also the GitHub organisation's name.)

## Analytics and the Terms page

Set `google_analytics` in `_config.yml` to the Google Analytics 4 measurement ID of a web
data stream (`G-...`). While it is empty or the placeholder `G-XXXXXXXXXX`, `head.html` adds
no analytics script. The Terms page (`terms.html`, linked from the footer) shows
`_includes/terms.md`, a copy of `TERMS.md` at the root of the repository; a pe-app test fails
if the two differ. Its last section describes the website's own analytics: keep it true if the
site's tracking changes.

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

## Feature pages (search-friendly guides)

Each task someone might search for has its own page in `features/` (for
example `features/sign-pdf.md` at /features/sign-pdf/), plus one page per
system (`pdf-editor-for-windows.md`, `-mac.md`, `-linux.md`). They use
`_layouts/feature.html`, which adds the breadcrumb, the steps, the questions
(also marked up for search engines), links to related pages and the download
call to action. Front matter: `title` (under about 50 characters; " | Pagefern"
is added), `description` (under about 160), `h1`, `lede`, `summary` (one line
for the guide cards), `keywords`, `steps`, `faq`, `related` (permalinks) and
`covers`, the titles in `_data/features.yml` the page explains, so those
feature cards link to it. `feature_page: true` and `order` put a page in the
guide grid on the features page and in the footer.

When a feature lands:

- If a page covers it, update that page's text and questions, and add the
  feature's title to its `covers`. Notes written with
  `{% include planned.html title="..." %}` disappear by themselves once the
  feature's status is `available`, but questions that call a feature planned
  don't: search `features/` for its name.
- Otherwise add a new page in `features/` by copying a similar one.
- The coming-soon page (`features/coming-soon.md`) lists the coming-soon items
  from `features.yml` by itself.

Only say what the released app does, and keep the "not yet" notes honest.

### Home page tasks, screenshots and icons

- `_data/tasks.yml` groups the guide pages by job ("Edit and write", "Sign and
  protect" and so on) for the "What do you need to do?" grid on the home and
  features pages. Each entry is a guide's permalink and an icon name. A new
  `feature_page` that isn't listed still shows, under "More"; add it to the
  right group.
- `_data/showcase.yml` is the tabbed "See it in action" strip on the home page.
- Screenshots live in `assets/img/screens/` as WebP, each in two widths
  (`name.webp` 1200 px and `name-720.webp`). A guide page shows one under its
  heading when its front matter has
  `screenshot: { image: name, alt: "what the picture shows" }`. Use real app
  screenshots only.
- Icons are a small SVG sprite in `_includes/icons.html`; use one with
  `{% include icon.html name="redact" %}`.
- The home page's `announce:` front matter (`text`, `url`) is the small
  "New:" link above the heading. Remove it to hide the link.
- Front matter values are YAML: put a value in quotes when it contains a
  colon followed by a space, or the page loses its layout. Liquid such as
  `{{ site.product_name }}` is not expanded in front matter; write the name.

## Search engines

`jekyll-sitemap` writes `/pagefern/sitemap.xml`. Crawlers only read
`robots.txt` at the root of a domain, so the copy here is not used on
pagefern.github.io/pagefern; instead, add the site to Google Search Console
and Bing Webmaster Tools and submit
https://pagefern.github.io/pagefern/sitemap.xml there. To verify ownership
with a meta tag, set `webmaster_verifications: { google: "...", bing: "..." }`
in `_config.yml`; `jekyll-seo-tag` writes the tags.

`google8483615609a73013.html` is the Google Search Console ownership file.
It has no front matter, so Jekyll copies it unchanged to
https://pagefern.github.io/pagefern/google8483615609a73013.html, and
`_config.yml` keeps it out of the sitemap. Don't remove or rename it.

`llms.txt` and `llms-full.txt` (in the https://llmstxt.org format) tell AI
assistants what Pagefern is and where its pages are. `llms.txt` lists every
feature and platform page by itself and `llms-full.txt` lists the available
features in `_data/features.yml`, so both stay current; only the summary
paragraph at the top of `llms.txt` is written by hand, so update it when a
big feature lands.

## Previewing locally

    cd docs
    bundle install
    bundle exec jekyll serve --baseurl /pagefern

Then open http://localhost:4000/pagefern/.
