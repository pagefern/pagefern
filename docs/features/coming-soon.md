---
layout: feature
title: Coming soon to the open source PDF editor
description: >-
  What is planned next for the free, open source PDF editor: smaller scanned PDFs,
  searchable scans (OCR), certificate signing, full redaction, shapes and more fonts.
permalink: /features/coming-soon/
eyebrow: Roadmap
h1: Coming soon
crumb: Coming soon
lede: >-
  These features are planned but not in the app yet. Each one moves to the features page as
  soon as it works in a release.
summary: The features that are planned next.
keywords: PDF editor roadmap, OCR PDF open source, compress scanned PDF, certificate signing PDF, PDF redaction open source
---
{%- assign planned_count = 0 -%}
{%- for group in site.data.features -%}{%- for f in group.items -%}{%- if f.status == "coming-soon" -%}
{%- assign planned_count = planned_count | plus: 1 %}
<div class="planned-item" id="{{ f.title | slugify }}">
  <h2>{{ f.title }}</h2>
  <p>{{ f.text }}</p>
</div>
{%- endif -%}{%- endfor -%}{%- endfor %}
{%- if planned_count == 0 %}
<p>Everything that was planned has shipped. See <a href="{{ '/features/' | relative_url }}">every feature</a>.</p>
{%- endif %}

## Help decide what comes next

{{ site.product_name }} is open source, and a human maintainer chooses what the AI builds next.
[Suggest a feature or vote on one on GitHub]({{ site.repository_url }}/issues). Dates aren't
promised, because each feature ships only once it works and its tests pass.
