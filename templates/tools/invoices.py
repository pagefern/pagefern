#!/usr/bin/env python3
"""Writes the ready-to-use invoice templates (samples 15 to 20) and keeps the
five shared themes in step across every invoice template, 10-invoice
included. Edit this file, then run: python3 -I templates/tools/invoices.py

Each invoice template names its colours (`colors`) and uses them as @name, so
a theme can restyle it without touching the data. Theme keys are the same in
every invoice template: classic, ink, navy, forest, sunset."""
import json, pathlib, copy

root = pathlib.Path(__file__).resolve().parent.parent / "samples"

# ---- Colours and themes shared by every invoice template --------------------

COLORS = {
    "ink": "#1f2328",        # body text
    "muted": "#57606a",      # small print
    "faint": "#6b7280",      # field labels
    "accent": "#0e7490",     # titles and rules
    "highlight": "#0e7490",  # the amount due
    "head_bg": "#0e7490",    # item table header
    "head_ink": "#ffffff",
    "line": "#d0d7de",       # hairlines
    "stripe": "#f6f8fa",     # every second row
    "soft": "#eaeef2",       # second tables, boxes
    "soft_ink": "#1f2328",
    "band_bg": "#0e7490",    # the banner, in themes that have one
    "band_ink": "#ffffff",
    "band_muted": "#d4ecf1",
    "good": "#1a7f37",
    "bad": "#cf222e",
}

THEMES = {
    "classic": {
        "label": "Classic teal",
        "description": "Teal accents, a filled table header, sans-serif throughout.",
        "vars": {"banded": "false"},
    },
    "ink": {
        "label": "Ink",
        "description": "Black and grey for plain printing, serif headings, a ruled table header.",
        "colors": {"accent": "#111827", "highlight": "#111827", "head_bg": "none", "head_ink": "#111827",
                   "line": "#9ca3af", "stripe": "none", "soft": "#f3f4f6", "band_bg": "#111827", "band_muted": "#d1d5db"},
        "styles": {"title": {"font": "Serif", "transform": "upper", "letter_spacing": 1.5},
                   "seller": {"font": "Serif"}, "grand": {"font": "Serif"},
                   "th": {"transform": "upper", "letter_spacing": 0.4}},
        "vars": {"banded": "false"},
    },
    "navy": {
        "label": "Navy and gold",
        "description": "A navy banner across the top, gold totals, serif headings.",
        "colors": {"accent": "#1e3a5f", "highlight": "#8a6d1d", "head_bg": "#1e3a5f", "line": "#c8d1dc",
                   "stripe": "#f4f6f9", "soft": "#e7ecf2", "band_bg": "#1e3a5f", "band_ink": "#ffffff", "band_muted": "#c9d3e0"},
        "styles": {"title": {"font": "Serif"}, "seller": {"font": "Serif"}, "grand": {"font": "Serif"}},
        "vars": {"banded": "true"},
    },
    "forest": {
        "label": "Forest",
        "description": "Deep green, a soft table header and light row stripes.",
        "colors": {"accent": "#2f6b3a", "highlight": "#2f6b3a", "head_bg": "#e1eee3", "head_ink": "#1f4a28",
                   "line": "#cddfd0", "stripe": "#f4f9f5", "soft": "#e9f2eb", "soft_ink": "#1f4a28"},
        "styles": {"label": {"letter_spacing": 0.6}},
        "vars": {"banded": "false"},
    },
    "sunset": {
        "label": "Sunset",
        "description": "Warm coral on a light peach banner, with roomier margins.",
        "colors": {"accent": "#c2410c", "highlight": "#c2410c", "head_bg": "#c2410c", "line": "#efd3c6",
                   "stripe": "#fff8f4", "soft": "#fdebe2", "soft_ink": "#7c2d12",
                   "band_bg": "#fff1ea", "band_ink": "#7c2d12", "band_muted": "#9a3412"},
        "vars": {"banded": "true"},
        "margin_a4": [36, 36, 36, 36],
    },
}

def themes_for(extra=None, a4=True):
    """The shared themes, with a template's own additions merged in."""
    out = {}
    for k, t in THEMES.items():
        t = copy.deepcopy(t)
        m = t.pop("margin_a4", None)
        if m and a4:
            t["margin"] = m
        for part, more in ((extra or {}).get(k) or {}).items():
            if part == "styles":
                for s, keys in more.items():
                    t.setdefault("styles", {}).setdefault(s, {}).update(keys)
            elif isinstance(more, dict):
                t.setdefault(part, {}).update(more)
            else:
                t[part] = more
        out[k] = t
    return out

STYLES = {
    "base": {"font": "Sans", "size": 8.5, "color": "@ink", "line_height": 1.35},
    "small": {"size": 7, "color": "@muted"},
    "label": {"size": 6.5, "color": "@faint", "transform": "upper", "letter_spacing": 0.3},
    "strong": {"weight": "bold"},
    "title": {"size": 18, "weight": "bold", "color": "@accent"},
    "seller": {"size": 12, "weight": "bold"},
    "th": {"size": 7, "weight": "bold", "color": "@head_ink"},
    "num": {"align": "right", "tabular_numbers": True},
    "carry": {"italic": True, "color": "@muted"},
    "grand": {"size": 11, "weight": "bold", "color": "@highlight"},
}

# ---- Building blocks --------------------------------------------------------

def t(text, style=None, **kw):
    b = {"type": "text", "text": text}
    if style is not None:
        b["style"] = style
    b.update(kw)
    return b

def p(text, style=None, **kw):
    b = {"type": "paragraph", "text": text}
    if style is not None:
        b["style"] = style
    b.update(kw)
    return b

def col(blocks, width=None, **kw):
    c = {}
    if width is not None:
        c["width"] = width
    c.update(kw)
    c["blocks"] = blocks
    return c

def row(columns, **kw):
    r = {"type": "row"}
    r.update(kw)
    r["columns"] = columns
    return r

def field(label, value, when=None, style=None):
    c = col([t(label, "label"), t(value, style)])
    if when:
        c["when"] = when
    return c

def header(title, sub, seller_lines, logo="seller.logo", name="seller.name", title_width=170):
    """The top of the first page, plain or as a banner, as the theme says."""
    def build(banded):
        ink = {"color": "@band_ink"} if banded else None
        dim = {"color": "@band_muted"} if banded else None
        def st(base, extra):
            if extra is None:
                return base
            return [base, extra] if base else extra
        cols = []
        if logo:
            cols.append(col([{"type": "image", "src": "{{ %s }}" % logo, "width": 44, "height": 44, "missing": "hide", "alt": "{{ %s }}" % name}], 44, when="%s != null" % logo))
        cols.append(col([t("{{ %s }}" % name, st("seller", ink))] + [
            (p(x, st("small", dim)) if i == 0 else t(x, st("small", dim), **({"when": w} if w else {})))
            for i, (x, w) in enumerate(seller_lines)], "1fr"))
        cols.append(col([t(title, st("title", {**(ink or {}), "align": "right"})),
                         t(sub, st("small", {**(dim or {}), "align": "right", "weight": "bold"}))], title_width))
        r = row(cols, label="Seller and title (banner)" if banded else "Seller and title", when="$banded" if banded else "!$banded", gap=12)
        r = {"id": "head_banner" if banded else "head", **r}
        if banded:
            r["background"] = "@band_bg"
            r["padding"] = [12, 14]
            r["border"] = {"width": 0, "radius": 4}
        return r
    return [build(False), build(True)]

def meta(fields, **kw):
    r = row([field(*f) for f in fields], label="Details", margin=[10, 0, 0, 0],
            border={"width": 0.6, "color": "@line", "sides": "tb"}, padding=[6, 0], gap=10)
    r.update(kw)
    return r

def page_footer(left):
    return [{"on": "all", "height": 18, "gap": 6, "blocks": [
        row([col([t(left, "small")]), col([t("Page {{ $page }} of {{ $pages }}", ["small", {"align": "right"}])], 90)],
            border={"width": 0.4, "color": "@line", "sides": "t"}, padding=[4, 0, 0, 0])]}]

def page_header_rest(text):
    return [{"on": "rest", "height": 24, "gap": 8, "blocks": [
        row([col([t(text, "small")])], border={"width": 0.6, "color": "@accent", "sides": "b"}, padding=[0, 0, 4, 0])]}]

def items_table(each, as_, columns, **kw):
    tb = {"type": "table", "id": "items", "label": "Line items", "each": each, "as": as_,
          "header": {"repeat": True, "style": "th", "background": "@head_bg"},
          "rows": {"padding": [3, 3], "stripe": "@stripe", "orphans": 2, "widows": 2},
          "grid": "rows", "grid_line": {"width": 0.3, "color": "@line"},
          "columns": columns}
    tb.update(kw)
    return tb

def num_col(header, cell, width, strong=False, **kw):
    c = {"header": header, "cell": cell, "width": width, "align": "right", "style": ["num", "strong"] if strong else "num"}
    c.update(kw)
    return c

def summary(lines, width=200):
    return col([{"type": "summary", "label_width": "1fr", "value_width": 90, "lines": lines}], width)

def sline(label, value, when=None, style=None, rule=False):
    l = {"label": label, "value": value}
    if when:
        l["when"] = when
    if style:
        l["style"] = style
    if rule:
        l["rule_above"] = True
    return l

def bank_block(lines, qr=None):
    left = col([t("Bank details", "label")] + [t(x, **({"when": w} if w else {})) for x, w in lines], "1fr")
    cols = [left]
    if qr:
        value, when = qr
        cols.append(col([{"type": "qr", "label": "UPI payment QR", "value": value, "width": 62, "height": 62, "quiet_zone": 1},
                         t("Scan to pay", ["small", {"align": "center"}])], 62, when=when))
    return row(cols, gap=10)

def sign_block(for_name, signer="signatory"):
    return col([t("For {{ %s }}" % for_name, ["small", {"align": "right"}]),
                {"type": "image", "src": "{{ %s.signature }}" % signer, "when": "%s.signature != null" % signer, "height": 34, "fit": "contain", "position": "right", "missing": "hide"},
                t("{{ %s.name }}, authorised signatory" % signer, ["small", {"align": "right"}])], 170, valign="bottom")

def terms_block(extra=None):
    blocks = [t("Terms", "label"),
              {"type": "list", "each": "terms ?? []", "marker": "number", "text": "{{ @ }}", "style": "small", "gap": 1},
              p("{{ notes }}", "small", when="notes != null", markup="inline", margin=[4, 0, 0, 0])]
    return col(blocks + (extra or []), "1fr")

def base(name, description, locale, currency, samples, schema, a4=True, extra_themes=None, timezone=None):
    tpl = {"$schema": "../../schema/template.schema.json", "format": "pagefern-template/1",
           "name": name, "description": description, "locale": locale}
    if timezone:
        tpl["timezone"] = timezone
    tpl["currency"] = currency
    tpl["options"] = {"rounding": "half_up", "missing": "error"}
    tpl["styles"] = copy.deepcopy(STYLES)
    tpl["colors"] = dict(COLORS)
    tpl["themes"] = themes_for(extra_themes, a4)
    tpl["data"] = {"samples": samples, "schema": schema}
    return tpl

MONEY = {"type": "string", "pattern": "^-?[0-9]+(\\.[0-9]{1,2})?$"}
DATE = {"type": "string", "format": "date"}
STR = {"type": "string"}
LINES = {"type": "array", "items": STR}

def obj(required, props, **kw):
    o = {"type": "object", "required": required, "properties": props}
    o.update(kw)
    return o

# ---- 15: service or freelancer invoice -------------------------------------

def service_invoice():
    tpl = base(
        "Service invoice",
        "For freelancers, consultants and agencies: hours or fixed fees, SAC codes, GST as CGST and SGST or IGST when the seller has a GSTIN (left out when not), TDS the client deducts, amount payable in words, bank details and a UPI QR code.",
        "en-IN", "INR", {"agency_gst": "input.json", "freelancer": "input-freelancer.json"},
        obj(["invoice", "seller", "client", "items"], {
            "invoice": obj(["number", "date", "due_date"], {"number": STR, "date": DATE, "due_date": DATE, "project": STR, "period": STR}),
            "seller": obj(["name", "address"], {"name": STR, "address": LINES, "email": STR, "phone": STR, "gstin": STR, "pan": STR, "state_code": STR}),
            "client": obj(["name", "address"], {"name": STR, "attention": STR, "address": LINES, "gstin": STR, "state_code": STR}),
            "items": {"type": "array", "minItems": 1, "items": obj(["description", "qty", "unit", "rate"], {
                "description": STR, "details": STR, "sac": STR, "qty": {"type": "number", "exclusiveMinimum": 0}, "unit": STR, "rate": MONEY})},
            "gst_pct": {"enum": [0, 5, 12, 18, 28]},
            "tds_pct": {"type": "number", "minimum": 0, "maximum": 30},
        }), timezone="Asia/Kolkata")
    tpl["options"]["pdf"] = {"title": "Invoice {{ invoice.number }}", "author": "{{ seller.name }}", "subject": "Invoice for {{ client.name }}"}
    tpl["vars"] = {
        "banded": "false",
        "has_gst": "seller.gstin != null && (gst_pct ?? 0) > 0",
        "intra": "$has_gst && seller.state_code == client.state_code",
        "has_sac": "any(items, @.sac != null)",
        "subtotal": "sum(items, @.amount)",
        "cgst": "$intra ? round($subtotal * gst_pct / 200, 2) : 0",
        "sgst": "$intra ? round($subtotal * gst_pct / 200, 2) : 0",
        "igst": "$has_gst && !$intra ? round($subtotal * gst_pct / 100, 2) : 0",
        "total": "$subtotal + $cgst + $sgst + $igst",
        "tds": "round($subtotal * (tds_pct ?? 0) / 100, 2)",
        "payable": "$total - $tds",
    }
    tpl["derive"] = {"items[]": {"amount": "round(@.qty * @.rate, 2)"}}
    tpl["page"] = {"size": "A4", "margin": [32, 32, 32, 32],
                   "headers": page_header_rest("{{ seller.name }} · Invoice {{ invoice.number }}"),
                   "footers": page_footer("{{ seller.email ?? '' }}{{ seller.phone != null ? ' · ' + seller.phone : '' }}")}
    tpl["body"] = header("{{ $has_gst ? 'Tax invoice' : 'Invoice' }}", "{{ invoice.number }}",
                         [("{{ seller.address | join(', ') }}", None),
                          ("GSTIN {{ seller.gstin }}", "seller.gstin != null"),
                          ("PAN {{ seller.pan }}", "seller.pan != null && seller.gstin == null")]) + [
        meta([("Invoice no.", "{{ invoice.number }}", None, "strong"),
              ("Date", "{{ invoice.date | date('d MMM yyyy') }}"),
              ("Due", "{{ invoice.due_date | date('d MMM yyyy') }}"),
              ("Project", "{{ invoice.project }}", "invoice.project != null"),
              ("Period", "{{ invoice.period }}", "invoice.period != null")]),
        row([col([t("Billed to", "label"), t("{{ client.name }}", "strong"),
                  t("Attn: {{ client.attention }}", when="client.attention != null"),
                  p("{{ client.address | join('\n') }}"),
                  t("GSTIN {{ client.gstin }}", when="client.gstin != null")], "1fr"),
             col([t("Amount payable", ["label", {"align": "right"}]),
                  t("{{ $payable | currency }}", ["grand", {"size": 16, "align": "right"}]),
                  t("due {{ invoice.due_date | date('d MMM yyyy') }}", ["small", {"align": "right"}])], 180)],
            label="Client and amount due", gap=14, margin=[10, 0, 12, 0]),
        items_table("items", "i", [
            {"header": "#", "cell": "{{ $number }}", "width": 18, "align": "right", "style": "num"},
            {"header": "Description", "width": "1fr", "blocks": [
                t("{{ i.description }}", "strong"), p("{{ i.details }}", "small", when="i.details != null")]},
            {"header": "SAC", "when": "$has_sac", "cell": "{{ i.sac ?? '' }}", "width": 46},
            num_col("Qty", "{{ i.qty | number }} {{ i.unit }}", 60),
            num_col("Rate", "{{ i.rate | number(2) }}", 64),
            num_col("Amount", "{{ i.amount | number(2) }}", 72, strong=True)],
            footer={"rows": [["", "Subtotal", "", "", "", "{{ $subtotal | number(2) }}"]], "style": "strong", "keep_with_rows": 2}),
        {"type": "group", "id": "totals", "label": "Totals and payment", "keep_together": True, "margin": [12, 0, 0, 0], "blocks": [
            row([col([t("Amount payable in words", "label"),
                      p("{{ $payable | words }}", {"italic": True}, margin=[0, 0, 8, 0]),
                      bank_block([("{{ payment.account_name }}", None), ("{{ payment.bank }}", None),
                                  ("A/c {{ payment.account }} · IFSC {{ payment.ifsc }}", None),
                                  ("UPI {{ payment.upi_id }}", "payment.upi_id != null")],
                                 ("upi://pay?pa={{ payment.upi_id }}&pn={{ seller.name | url }}&am={{ $payable | number(2, grouping: false) }}&cu=INR&tn={{ invoice.number | url }}",
                                  "payment.upi_id != null"))], "1fr"),
                 summary([sline("Subtotal", "{{ $subtotal | currency }}"),
                          sline("CGST {{ gst_pct / 2 }}%", "{{ $cgst | currency }}", "$intra"),
                          sline("SGST {{ gst_pct / 2 }}%", "{{ $sgst | currency }}", "$intra"),
                          sline("IGST {{ gst_pct }}%", "{{ $igst | currency }}", "$has_gst && !$intra"),
                          sline("Invoice total", "{{ $total | currency }}", None, "strong", True),
                          sline("Less TDS {{ tds_pct }}%", "−{{ $tds | currency }}", "$tds > 0"),
                          sline("Amount payable", "{{ $payable | currency }}", None, "grand", True)])], gap=14),
            {"type": "rule", "line": {"width": 0.4, "color": "@line"}, "margin": [8, 0]},
            row([terms_block([t("GST is not charged: the supplier is not registered under GST.", "small", when="seller.gstin == null", margin=[4, 0, 0, 0])]),
                 sign_block("seller.name")], gap=14)]}]
    return tpl

# ---- 16: proforma invoice ---------------------------------------------------

def gst_lines_schema():
    return {"type": "array", "minItems": 1, "items": obj(["name", "hsn", "qty", "unit", "rate", "gst_pct"], {
        "name": STR, "description": STR, "hsn": STR, "qty": {"type": "number", "exclusiveMinimum": 0}, "unit": STR,
        "rate": MONEY, "gst_pct": {"enum": [0, 5, 12, 18, 28]}})}

GST_VARS = {
    "intra": "seller.state_code == place_of_supply.state_code",
    "taxable": "sum(lines, @.taxable)",
    "cgst": "sum(lines, @.cgst)",
    "sgst": "sum(lines, @.sgst)",
    "igst": "sum(lines, @.igst)",
    "before_round": "$taxable + $cgst + $sgst + $igst",
    "grand_total": "round($before_round, 0)",
    "round_off": "$grand_total - $before_round",
}
GST_DERIVE = {"lines[]": {
    "taxable": "round(@.qty * @.rate, 2)",
    "cgst": "$intra ? round(@.taxable * @.gst_pct / 200, 2) : 0",
    "sgst": "$intra ? round(@.taxable * @.gst_pct / 200, 2) : 0",
    "igst": "$intra ? 0 : round(@.taxable * @.gst_pct / 100, 2)",
    "amount": "@.taxable + @.cgst + @.sgst + @.igst"}}

def gst_items(as_="l"):
    return items_table("lines", as_, [
        {"header": "#", "cell": "{{ $number }}", "width": 16, "align": "right", "style": "num"},
        {"header": "Item", "width": "1fr", "blocks": [t("{{ %s.name }}" % as_, "strong"), p("{{ %s.description }}" % as_, "small", when="%s.description != null" % as_)]},
        {"header": "HSN", "cell": "{{ %s.hsn }}" % as_, "width": 42},
        num_col("Qty", "{{ %s.qty | number }} {{ %s.unit }}" % (as_, as_), 48),
        num_col("Rate", "{{ %s.rate | number(2) }}" % as_, 54),
        num_col("Taxable", "{{ %s.taxable | number(2) }}" % as_, 62),
        num_col("GST", "{{ %s.gst_pct }}%%" % as_, 30),
        num_col("Amount", "{{ %s.amount | number(2) }}" % as_, 66, strong=True)],
        footer={"rows": [["", "Total ({{ count(lines) }} items)", "", "", "", "{{ $taxable | number(2) }}", "", "{{ $before_round | number(2) }}"]],
                "style": "strong", "keep_with_rows": 2})

def gst_summary_lines(total_label):
    return [sline("Taxable value", "{{ $taxable | currency }}"),
            sline("CGST", "{{ $cgst | currency }}", "$intra"),
            sline("SGST", "{{ $sgst | currency }}", "$intra"),
            sline("IGST", "{{ $igst | currency }}", "!$intra"),
            sline("Round off", "{{ $round_off | currency }}", "$round_off != 0", "small"),
            sline(total_label, "{{ $grand_total | currency }}", None, "grand", True)]

def gst_parties(left_label, right_label="Ship to"):
    return row([
        col([t(left_label, "label"), t("{{ buyer.name }}", "strong"), p("{{ buyer.address | join('\n') }}"),
             t("GSTIN {{ buyer.gstin }}", when="buyer.gstin != null")], "1fr"),
        col([t(right_label, "label"),
             {"type": "if", "test": "ship_to != null",
              "then": [t("{{ ship_to.name }}", "strong"), p("{{ ship_to.address | join('\n') }}")],
              "else": [t("Same as above", {"italic": True, "color": "@faint"})]}], "1fr")],
        label="Buyer and ship to", gap=14, margin=[8, 0, 10, 0])

SELLER_LINES = [("{{ seller.address | join(', ') }}", None),
                ("GSTIN {{ seller.gstin }} · State {{ seller.state }} ({{ seller.state_code }})", None)]

def seller_schema():
    return obj(["name", "address", "gstin", "state", "state_code"], {"name": STR, "address": LINES, "gstin": STR, "state": STR, "state_code": STR, "logo": STR})

def buyer_schema():
    return obj(["name", "address"], {"name": STR, "address": LINES, "gstin": STR})

def proforma_invoice():
    tpl = base(
        "Proforma invoice",
        "A quotation in invoice form, sent before supply: validity date, CGST and SGST or IGST by place of supply, the advance to pay now and the balance on delivery, delivery and payment terms, bank details and a UPI QR for the advance. Marked as not a tax invoice.",
        "en-IN", "INR", {"quote": "input.json", "interstate": "input-interstate.json"},
        obj(["proforma", "seller", "buyer", "place_of_supply", "lines"], {
            "proforma": obj(["number", "date", "valid_until"], {"number": STR, "date": DATE, "valid_until": DATE, "reference": STR}),
            "seller": seller_schema(), "buyer": buyer_schema(),
            "place_of_supply": obj(["state", "state_code"], {"state": STR, "state_code": STR}),
            "lines": gst_lines_schema(),
            "advance_pct": {"type": "number", "minimum": 0, "maximum": 100},
            "delivery": obj([], {"terms": STR, "lead_time": STR}),
        }), timezone="Asia/Kolkata")
    tpl["options"]["pdf"] = {"title": "Proforma invoice {{ proforma.number }}", "author": "{{ seller.name }}"}
    tpl["vars"] = {"banded": "false", **GST_VARS,
                   "advance": "round($grand_total * (advance_pct ?? 0) / 100, 0)",
                   "balance": "$grand_total - $advance"}
    tpl["derive"] = copy.deepcopy(GST_DERIVE)
    tpl["page"] = {"size": "A4", "margin": [28, 28, 30, 28],
                   "headers": page_header_rest("{{ seller.name }} · Proforma invoice {{ proforma.number }}"),
                   "footers": page_footer("This is a proforma invoice, not a tax invoice. A tax invoice is issued on supply.")}
    tpl["body"] = header("Proforma invoice", "Not a tax invoice", SELLER_LINES) + [
        meta([("Proforma no.", "{{ proforma.number }}", None, "strong"),
              ("Date", "{{ proforma.date | date('d MMM yyyy') }}"),
              ("Valid until", "{{ proforma.valid_until | date('d MMM yyyy') }}", None, "strong"),
              ("Place of supply", "{{ place_of_supply.state }} ({{ place_of_supply.state_code }})"),
              ("Your reference", "{{ proforma.reference }}", "proforma.reference != null")]),
        gst_parties("Quoted to", "Deliver to"),
        gst_items(),
        {"type": "group", "id": "totals", "label": "Totals, advance and terms", "keep_together": True, "margin": [12, 0, 0, 0], "blocks": [
            row([col([t("Amount in words", "label"), p("{{ $grand_total | words }}", {"italic": True}, margin=[0, 0, 8, 0]),
                      row([col([t("Delivery", "label"), t("{{ delivery.terms }}", when="delivery.terms != null"),
                                t("Lead time: {{ delivery.lead_time }}", when="delivery.lead_time != null")], "1fr")],
                          when="delivery != null"),
                      ], "1fr"),
                 summary(gst_summary_lines("Proforma total") + [
                     sline("Advance {{ advance_pct }}% now", "{{ $advance | currency }}", "$advance > 0", "strong", True),
                     sline("Balance on delivery", "{{ $balance | currency }}", "$advance > 0")])], gap=14),
            row([col([t("Pay the advance to", "label"), t("{{ payment.bank }} · A/c {{ payment.account }} · IFSC {{ payment.ifsc }}"),
                      t("UPI {{ payment.upi_id }}", when="payment.upi_id != null")], "1fr"),
                 col([{"type": "qr", "label": "UPI QR for the advance", "width": 58, "height": 58, "quiet_zone": 1,
                       "value": "upi://pay?pa={{ payment.upi_id }}&pn={{ seller.name | url }}&am={{ $advance | number(2, grouping: false) }}&cu=INR&tn={{ proforma.number | url }}"}],
                     58, when="payment.upi_id != null && $advance > 0")],
                gap=10, padding=[8, 10], margin=[10, 0, 0, 0], background="@soft", border={"width": 0, "radius": 4}),
            {"type": "rule", "line": {"width": 0.4, "color": "@line"}, "margin": [8, 0]},
            row([terms_block(), sign_block("seller.name")], gap=14)]}]
    return tpl

# ---- 17: export / commercial invoice ---------------------------------------

def export_invoice():
    tpl = base(
        "Export invoice",
        "A commercial invoice for goods shipped abroad: exporter IEC and GSTIN, consignee and notify party, ports, vessel, Incoterms, HS codes, packages and weights, freight and insurance, value in words in the invoice currency, the LUT line for zero-rated supply, bank and SWIFT details, and the usual declaration.",
        "en-US", "USD", {"sea_freight": "input.json", "air_freight": "input-air.json"},
        obj(["invoice", "exporter", "consignee", "shipment", "items", "packages"], {
            "invoice": obj(["number", "date"], {"number": STR, "date": DATE, "currency": {"type": "string", "pattern": "^[A-Z]{3}$"}, "buyer_order": STR, "buyer_order_date": DATE}),
            "exporter": obj(["name", "address", "iec"], {"name": STR, "address": LINES, "iec": STR, "gstin": STR, "email": STR, "logo": STR}),
            "consignee": obj(["name", "address", "country"], {"name": STR, "address": LINES, "country": STR}),
            "notify": obj(["name"], {"name": STR, "address": LINES}),
            "shipment": obj(["incoterms", "port_loading", "port_discharge", "origin_country", "destination_country"], {
                "incoterms": STR, "port_loading": STR, "port_discharge": STR, "final_destination": STR, "carrier": STR,
                "origin_country": STR, "destination_country": STR, "payment_terms": STR}),
            "items": {"type": "array", "minItems": 1, "items": obj(["description", "hs_code", "qty", "unit", "rate"], {
                "marks": STR, "description": STR, "hs_code": STR, "qty": {"type": "number", "exclusiveMinimum": 0}, "unit": STR, "rate": MONEY})},
            "packages": obj(["count", "kind", "net_kg", "gross_kg"], {"count": {"type": "integer"}, "kind": STR, "net_kg": {"type": "number"}, "gross_kg": {"type": "number"}, "dimensions": STR}),
            "charges": obj([], {"freight": MONEY, "insurance": MONEY}),
            "lut_arn": STR,
        }))
    tpl["options"]["pdf"] = {"title": "Commercial invoice {{ invoice.number }}", "author": "{{ exporter.name }}"}
    tpl["vars"] = {"banded": "false",
                   "cur": "invoice.currency ?? 'USD'",
                   "goods": "sum(items, @.amount)",
                   "freight": "number(charges.freight ?? '0')",
                   "insurance": "number(charges.insurance ?? '0')",
                   "total": "$goods + $freight + $insurance"}
    tpl["derive"] = {"items[]": {"amount": "round(@.qty * @.rate, 2)"}}
    tpl["page"] = {"size": "A4", "margin": [28, 28, 30, 28],
                   "headers": page_header_rest("{{ exporter.name }} · Commercial invoice {{ invoice.number }}"),
                   "footers": page_footer("IEC {{ exporter.iec }}{{ exporter.gstin != null ? ' · GSTIN ' + exporter.gstin : '' }}")}
    box = {"border": {"width": 0.6, "color": "@line"}, "padding": [5, 6]}
    def cell(label, value, when=None, width="1fr"):
        c = col([t(label, "label"), t(value)], width, **box)
        if when:
            c["when"] = when
        return c
    tpl["body"] = header("Commercial invoice", "{{ invoice.number }}",
                         [("{{ exporter.address | join(', ') }}", None),
                          ("IEC {{ exporter.iec }}{{ exporter.gstin != null ? ' · GSTIN ' + exporter.gstin : '' }}", None)],
                         logo="exporter.logo", name="exporter.name", title_width=210) + [
        meta([("Invoice no.", "{{ invoice.number }}", None, "strong"),
              ("Date", "{{ invoice.date | date('d MMM yyyy') }}"),
              ("Buyer's order", "{{ invoice.buyer_order }}{{ invoice.buyer_order_date != null ? ', ' + (invoice.buyer_order_date | date('d MMM yyyy')) : '' }}", "invoice.buyer_order != null"),
              ("Incoterms", "{{ shipment.incoterms }}", None, "strong"),
              ("Currency", "{{ $cur }}")]),
        row([col([t("Consignee", "label"), t("{{ consignee.name }}", "strong"), p("{{ consignee.address | join('\n') }}"), t("{{ consignee.country }}")], "1fr"),
             col([t("Notify party", "label"),
                  {"type": "if", "test": "notify != null",
                   "then": [t("{{ notify.name }}", "strong"), p("{{ notify.address | join('\n') }}", when="notify.address != null")],
                   "else": [t("Same as consignee", {"italic": True, "color": "@faint"})]}], "1fr")],
            label="Consignee and notify party", gap=14, margin=[8, 0, 8, 0]),
        {"type": "grid", "label": "Shipment", "columns": 4, "gap": 0, "margin": [0, 0, 10, 0], "blocks": [
            {"type": "group", **box, "blocks": [t("Country of origin", "label"), t("{{ shipment.origin_country }}")]},
            {"type": "group", **box, "blocks": [t("Final destination", "label"), t("{{ shipment.final_destination ?? shipment.destination_country }}")]},
            {"type": "group", **box, "blocks": [t("Port of loading", "label"), t("{{ shipment.port_loading }}")]},
            {"type": "group", **box, "blocks": [t("Port of discharge", "label"), t("{{ shipment.port_discharge }}")]},
            {"type": "group", **box, "blocks": [t("Vessel or flight", "label"), t("{{ shipment.carrier ?? '—' }}")]},
            {"type": "group", **box, "blocks": [t("Packages", "label"), t("{{ packages.count }} {{ packages.kind }}")]},
            {"type": "group", **box, "blocks": [t("Net / gross weight", "label"), t("{{ packages.net_kg | number(1) }} / {{ packages.gross_kg | number(1) }} kg")]},
            {"type": "group", **box, "blocks": [t("Payment terms", "label"), t("{{ shipment.payment_terms ?? '—' }}")]},
        ]},
        items_table("items", "i", [
            {"header": "Marks and nos.", "cell": "{{ i.marks ?? '' }}", "width": 82},
            {"header": "Description of goods", "width": "1fr", "cell": "{{ i.description }}"},
            {"header": "HS code", "cell": "{{ i.hs_code }}", "width": 52},
            num_col("Quantity", "{{ i.qty | number }} {{ i.unit }}", 62),
            num_col("Rate", "{{ i.rate | number(2) }}", 52),
            num_col("Amount", "{{ i.amount | number(2) }}", 70, strong=True)],
            footer={"rows": [["", "Total value of goods", "", "", "", "{{ $goods | number(2) }}"]], "style": "strong", "keep_with_rows": 2}),
        {"type": "group", "id": "totals", "label": "Totals, bank and declaration", "keep_together": True, "margin": [12, 0, 0, 0], "blocks": [
            row([col([t("Amount in words", "label"), p("{{ $total | words($cur) }}", {"italic": True}, margin=[0, 0, 8, 0]),
                      t("Bank details", "label"),
                      t("{{ bank.name }}"), t("A/c {{ bank.account }} · SWIFT {{ bank.swift }}"),
                      t("AD code {{ bank.ad_code }}", when="bank.ad_code != null")], "1fr"),
                 summary([sline("Value of goods", "{{ $goods | currency($cur) }}"),
                          sline("Freight", "{{ $freight | currency($cur) }}", "$freight > 0"),
                          sline("Insurance", "{{ $insurance | currency($cur) }}", "$insurance > 0"),
                          sline("Total {{ shipment.incoterms }}", "{{ $total | currency($cur) }}", None, "grand", True)])], gap=14),
            p("Supply meant for export under LUT without payment of IGST (ARN {{ lut_arn }}).", ["small", {"weight": "bold"}], when="lut_arn != null", margin=[8, 0, 0, 0]),
            {"type": "rule", "line": {"width": 0.4, "color": "@line"}, "margin": [8, 0]},
            row([col([t("Declaration", "label"),
                      p("We declare that this invoice shows the actual price of the goods described and that all particulars are true and correct.", "small")], "1fr"),
                 sign_block("exporter.name")], gap=14)]}]
    return tpl

# ---- 18: credit note -------------------------------------------------------

def credit_note():
    tpl = base(
        "Credit note",
        "A GST credit note against an earlier tax invoice, for goods returned or a price cut: the original invoice and its date, the reason, the lines credited with CGST and SGST or IGST reversed, the amount credited in words, and how it is settled.",
        "en-IN", "INR", {"return": "input.json", "price_cut": "input-price.json"},
        obj(["note", "original", "seller", "buyer", "place_of_supply", "lines"], {
            "note": obj(["number", "date", "reason"], {"number": STR, "date": DATE, "reason": STR, "settlement": STR}),
            "original": obj(["number", "date"], {"number": STR, "date": DATE}),
            "seller": seller_schema(), "buyer": buyer_schema(),
            "place_of_supply": obj(["state", "state_code"], {"state": STR, "state_code": STR}),
            "lines": gst_lines_schema(),
        }), timezone="Asia/Kolkata")
    tpl["options"]["pdf"] = {"title": "Credit note {{ note.number }}", "author": "{{ seller.name }}"}
    tpl["vars"] = {"banded": "false", **GST_VARS}
    tpl["derive"] = copy.deepcopy(GST_DERIVE)
    tpl["page"] = {"size": "A4", "margin": [28, 28, 30, 28],
                   "headers": page_header_rest("{{ seller.name }} · Credit note {{ note.number }}"),
                   "footers": page_footer("Credit note against tax invoice {{ original.number }}")}
    tpl["body"] = header("Credit note", "Original for recipient", SELLER_LINES) + [
        meta([("Credit note no.", "{{ note.number }}", None, "strong"),
              ("Date", "{{ note.date | date('d MMM yyyy') }}"),
              ("Against invoice", "{{ original.number }}", None, "strong"),
              ("Invoice date", "{{ original.date | date('d MMM yyyy') }}"),
              ("Place of supply", "{{ place_of_supply.state }} ({{ place_of_supply.state_code }})")]),
        row([col([t("Credited to", "label"), t("{{ buyer.name }}", "strong"), p("{{ buyer.address | join('\n') }}"),
                  t("GSTIN {{ buyer.gstin }}", when="buyer.gstin != null")], "1fr"),
             col([t("Reason", "label"), p("{{ note.reason }}")], "1fr", padding=[6, 8], background="@soft", border={"width": 0, "radius": 4})],
            label="Buyer and reason", gap=14, margin=[8, 0, 10, 0]),
        gst_items(),
        {"type": "text", "text": "Tax reversed", "style": "strong", "margin": [10, 0, 3, 0], "keep_with_next": True},
        {"type": "table", "id": "tax", "label": "Tax reversed by rate", "each": "group(lines, @.gst_pct)", "as": "g", "sort_by": "g.key",
         "header": {"repeat": True, "style": ["th", {"color": "@soft_ink"}], "background": "@soft"},
         "rows": {"padding": [2, 3]}, "grid": "all", "grid_line": {"width": 0.3, "color": "@line"},
         "columns": [
             {"header": "GST rate", "cell": "{{ g.key }}%", "width": 60},
             num_col("Taxable value", "{{ sum(g.items, @.taxable) | number(2) }}", "1fr"),
             num_col("CGST", "{{ sum(g.items, @.cgst) | number(2) }}", 80, when="$intra"),
             num_col("SGST", "{{ sum(g.items, @.sgst) | number(2) }}", 80, when="$intra"),
             num_col("IGST", "{{ sum(g.items, @.igst) | number(2) }}", 90, when="!$intra"),
             num_col("Total tax", "{{ sum(g.items, @.cgst + @.sgst + @.igst) | number(2) }}", 80)]},
        {"type": "group", "id": "totals", "label": "Totals and signature", "keep_together": True, "margin": [12, 0, 0, 0], "blocks": [
            row([col([t("Amount credited in words", "label"), p("{{ $grand_total | words }}", {"italic": True}, margin=[0, 0, 8, 0]),
                      t("Settlement", "label", when="note.settlement != null"), p("{{ note.settlement }}", when="note.settlement != null")], "1fr"),
                 summary(gst_summary_lines("Amount credited"))], gap=14),
            {"type": "rule", "line": {"width": 0.4, "color": "@line"}, "margin": [8, 0]},
            row([col([p("This credit note reduces the value of tax invoice {{ original.number }} dated {{ original.date | date('d MMM yyyy') }}. The buyer reduces its input tax credit by the tax shown.", "small")], "1fr"),
                 sign_block("seller.name")], gap=14)]}]
    return tpl

# ---- 19: retail receipt ----------------------------------------------------

def retail_receipt():
    tpl = base(
        "Retail receipt",
        "A till receipt on an 80 mm roll: store details, bill number and cashier, items at GST-inclusive prices, discount, rounded total, how it was paid and the change, the GST included by rate as CGST and SGST, and a QR code for feedback or returns.",
        "en-IN", "INR", {"groceries": "input.json", "cafe": "input-cafe.json"},
        obj(["store", "bill", "items", "payment"], {
            "store": obj(["name", "address"], {"name": STR, "address": LINES, "gstin": STR, "phone": STR, "logo": STR, "footer": STR}),
            "bill": obj(["number", "time"], {"number": STR, "time": {"type": "string"}, "cashier": STR, "counter": STR, "customer": STR}),
            "items": {"type": "array", "minItems": 1, "items": obj(["name", "qty", "price", "gst_pct"], {
                "name": STR, "qty": {"type": "number", "exclusiveMinimum": 0}, "price": MONEY, "gst_pct": {"enum": [0, 5, 12, 18, 28]}})},
            "discount": MONEY,
            "payment": obj(["method", "tendered"], {"method": STR, "tendered": MONEY, "reference": STR}),
            "qr": STR,
        }), a4=False, timezone="Asia/Kolkata",
        extra_themes={"ink": {"styles": {"base": {"font": "Mono", "size": 7.5}, "title": {"font": "Mono", "letter_spacing": 0}, "seller": {"font": "Mono"}, "grand": {"font": "Mono"}}}})
    tpl["styles"]["base"].update({"size": 7.5, "line_height": 1.3})
    tpl["styles"]["small"]["size"] = 6.5
    tpl["styles"]["title"]["size"] = 9
    tpl["styles"]["seller"].update({"size": 11, "align": "center"})
    tpl["styles"]["grand"]["size"] = 10
    tpl["options"]["pdf"] = {"title": "Receipt {{ bill.number }}", "author": "{{ store.name }}"}
    tpl["vars"] = {"banded": "false",
                   "gross": "sum(items, @.amount)",
                   "discount": "number(discount ?? '0')",
                   "net": "$gross - $discount",
                   "total": "round($net, 0)",
                   "round_off": "$total - $net",
                   "tendered": "number(payment.tendered)",
                   "change": "$tendered - $total",
                   "qty": "sum(items, @.qty)",
                   # GST is inside the prices: split each rate's share of the net back out.
                   "share": "$gross > 0 ? $net / $gross : 0",
                   "by_rate": "group(items, @.gst_pct)"}
    tpl["derive"] = {"items[]": {"amount": "round(@.qty * @.price, 2)"}}
    tpl["page"] = {"size": ["80mm", "200mm"], "margin": [14, 12, 14, 12]}
    center = {"align": "center"}
    def money_row(label, value, when=None, style=None):
        r = row([col([t(label, style)]), col([t(value, [style, "num"] if style else "num")], 70)])
        if when:
            r["when"] = when
        return r
    tpl["body"] = [
        {"type": "group", "label": "Store (banner)", "when": "$banded", "background": "@band_bg", "padding": [8, 6], "border": {"width": 0, "radius": 3}, "blocks": [
            t("{{ store.name }}", ["seller", {"color": "@band_ink"}]),
            p("{{ store.address | join(', ') }}", ["small", {"align": "center", "color": "@band_muted"}]),
            t("GSTIN {{ store.gstin }}", ["small", {"align": "center", "color": "@band_muted"}], when="store.gstin != null"),
            t("Ph {{ store.phone }}", ["small", {"align": "center", "color": "@band_muted"}], when="store.phone != null")]},
        {"type": "group", "label": "Store", "when": "!$banded", "blocks": [
            {"type": "image", "src": "{{ store.logo }}", "when": "store.logo != null", "height": 28, "fit": "contain", "position": "center", "missing": "hide"},
            t("{{ store.name }}", "seller"),
            p("{{ store.address | join(', ') }}", ["small", center]),
            t("GSTIN {{ store.gstin }}", ["small", center], when="store.gstin != null"),
            t("Ph {{ store.phone }}", ["small", center], when="store.phone != null")]},
        t("{{ store.gstin != null ? 'TAX INVOICE' : 'CASH BILL' }}", ["title", center], margin=[6, 0, 4, 0]),
        row([col([t("Bill {{ bill.number }}", "strong"), t("{{ bill.cashier != null ? 'Cashier ' + bill.cashier : '' }}{{ bill.counter != null ? ' · Counter ' + bill.counter : '' }}", "small")]),
             col([t("{{ bill.time | date('d MMM yyyy') }}", ["small", {"align": "right"}]), t("{{ bill.time | date('HH:mm') }}", ["small", {"align": "right"}])], 70)],
            border={"width": 0.5, "color": "@line", "style": "dashed", "sides": "tb"}, padding=[4, 0], label="Bill"),
        t("Customer: {{ bill.customer }}", "small", when="bill.customer != null", margin=[3, 0, 0, 0]),
        {"type": "table", "id": "items", "label": "Items", "each": "items", "as": "i", "margin": [4, 0, 0, 0],
         "header": {"repeat": True, "style": "th", "background": "@head_bg"},
         "rows": {"padding": [2, 2], "stripe": "@stripe"}, "grid": "none",
         "columns": [
             {"header": "Item", "width": "1fr", "cell": "{{ i.name }}"},
             num_col("Qty", "{{ i.qty | number }}", 26),
             num_col("Rate", "{{ i.price | number(2) }}", 38),
             num_col("Amt", "{{ i.amount | number(2) }}", 44)]},
        {"type": "group", "label": "Totals", "margin": [4, 0, 0, 0], "border": {"width": 0.5, "color": "@line", "style": "dashed", "sides": "t"}, "padding": [4, 0, 0, 0], "blocks": [
            money_row("Items {{ count(items) }} · Qty {{ $qty | number }}", "{{ $gross | number(2) }}"),
            money_row("Discount", "−{{ $discount | number(2) }}", "$discount > 0"),
            money_row("Round off", "{{ $round_off | number(2) }}", "$round_off != 0", "small"),
            row([col([t("TOTAL", "grand")]), col([t("{{ $total | currency }}", ["grand", "num"])], 80)], margin=[2, 0], label="Total"),
            money_row("Paid by {{ payment.method }}", "{{ $tendered | number(2) }}"),
            money_row("Change", "{{ $change | number(2) }}", "$change > 0"),
            t("Ref {{ payment.reference }}", "small", when="payment.reference != null")]},
        t("GST included", "label", margin=[6, 0, 2, 0], when="store.gstin != null"),
        {"type": "table", "id": "gst", "label": "GST included by rate", "when": "store.gstin != null", "each": "$by_rate", "as": "g", "sort_by": "g.key",
         "header": {"style": ["th", {"color": "@soft_ink"}], "background": "@soft"}, "rows": {"padding": [1, 2], "style": "small"}, "grid": "none",
         "columns": [
             {"header": "Rate", "cell": "{{ g.key }}%", "width": 28},
             num_col("Taxable", "{{ round(sum(g.items, @.amount) * $share * 100 / (100 + g.key), 2) | number(2) }}", "1fr"),
             num_col("CGST", "{{ round((sum(g.items, @.amount) * $share - round(sum(g.items, @.amount) * $share * 100 / (100 + g.key), 2)) / 2, 2) | number(2) }}", 40),
             num_col("SGST", "{{ round((sum(g.items, @.amount) * $share - round(sum(g.items, @.amount) * $share * 100 / (100 + g.key), 2)) / 2, 2) | number(2) }}", 40)]},
        {"type": "qr", "label": "Feedback or returns QR", "value": "{{ qr }}", "when": "qr != null", "width": 64, "height": 64, "align": "center", "margin": [8, 0, 2, 0], "quiet_zone": 1},
        p("{{ store.footer ?? 'Thank you for shopping with us.' }}", ["small", center], margin=[4, 0, 0, 0]),
    ]
    return tpl

# ---- 20: international invoice with VAT ------------------------------------

def vat_invoice():
    tpl = base(
        "VAT invoice",
        "An invoice for UK and European sales in any currency: seller VAT and company numbers, the customer's VAT number, lines at 20%, 5% or 0% VAT with a VAT summary by rate, a reverse charge note when the customer accounts for VAT, IBAN, BIC and sort code, and payment terms.",
        "en-GB", "GBP", {"uk_customer": "input.json", "eu_reverse_charge": "input-eu.json"},
        obj(["invoice", "seller", "buyer", "lines"], {
            "invoice": obj(["number", "date", "due_date", "currency"], {"number": STR, "date": DATE, "due_date": DATE, "currency": {"enum": ["GBP", "EUR", "USD", "CHF", "SEK", "DKK", "NOK", "PLN"]}, "po": STR, "supply_date": DATE}),
            "seller": obj(["name", "address", "vat_number"], {"name": STR, "address": LINES, "vat_number": STR, "company_number": STR, "email": STR, "logo": STR}),
            "buyer": obj(["name", "address", "country"], {"name": STR, "address": LINES, "country": STR, "vat_number": STR}),
            "lines": {"type": "array", "minItems": 1, "items": obj(["description", "qty", "unit_price", "vat_rate"], {
                "description": STR, "qty": {"type": "number", "exclusiveMinimum": 0}, "unit_price": MONEY, "vat_rate": {"enum": [0, 5, 20]}})},
            "reverse_charge": {"type": "boolean"},
            "vat_note": STR,
            "bank": obj(["name", "iban"], {"name": STR, "account_name": STR, "iban": STR, "bic": STR, "sort_code": STR, "account_number": STR}),
        }))
    tpl["options"]["pdf"] = {"title": "Invoice {{ invoice.number }}", "author": "{{ seller.name }}"}
    cur = "invoice.currency"
    tpl["vars"] = {"banded": "false",
                   "rc": "reverse_charge ?? false",
                   "net": "sum(lines, @.net)",
                   "vat": "sum(lines, @.vat)",
                   "total": "$net + $vat",
                   "rates": "group(lines, $rc ? 0 : @.vat_rate)"}
    tpl["derive"] = {"lines[]": {"net": "round(@.qty * @.unit_price, 2)",
                                 "vat": "$rc ? 0 : round(@.net * @.vat_rate / 100, 2)"}}
    tpl["page"] = {"size": "A4", "margin": [32, 32, 32, 32],
                   "headers": page_header_rest("{{ seller.name }} · Invoice {{ invoice.number }}"),
                   "footers": page_footer("{{ seller.name }}{{ seller.company_number != null ? ' · Company no. ' + seller.company_number : '' }} · VAT {{ seller.vat_number }}")}
    tpl["body"] = header("Invoice", "{{ invoice.number }}",
                         [("{{ seller.address | join(', ') }}", None),
                          ("VAT {{ seller.vat_number }}", None),
                          ("{{ seller.email }}", "seller.email != null")]) + [
        meta([("Invoice no.", "{{ invoice.number }}", None, "strong"),
              ("Invoice date", "{{ invoice.date | date('d MMM yyyy') }}"),
              ("Tax point", "{{ invoice.supply_date | date('d MMM yyyy') }}", "invoice.supply_date != null"),
              ("Due", "{{ invoice.due_date | date('d MMM yyyy') }}", None, "strong"),
              ("Your PO", "{{ invoice.po }}", "invoice.po != null")]),
        row([col([t("Bill to", "label"), t("{{ buyer.name }}", "strong"), p("{{ buyer.address | join('\n') }}"), t("{{ buyer.country }}"),
                  t("VAT {{ buyer.vat_number }}", when="buyer.vat_number != null")], "1fr"),
             col([t("Total due", ["label", {"align": "right"}]),
                  t("{{ $total | currency(%s) }}" % cur, ["grand", {"size": 16, "align": "right"}]),
                  t("by {{ invoice.due_date | date('d MMM yyyy') }}", ["small", {"align": "right"}])], 180)],
            label="Customer and amount due", gap=14, margin=[10, 0, 12, 0]),
        items_table("lines", "l", [
            {"header": "Description", "width": "1fr", "cell": "{{ l.description }}"},
            num_col("Qty", "{{ l.qty | number }}", 44),
            num_col("Unit price", "{{ l.unit_price | number(2) }}", 64),
            num_col("VAT", "{{ $rc ? 'RC' : (l.vat_rate | percent(0)) }}", 36),
            num_col("Net", "{{ l.net | number(2) }}", 72, strong=True)],
            footer={"rows": [["Net total", "", "", "", "{{ $net | number(2) }}"]], "style": "strong", "keep_with_rows": 2}),
        {"type": "group", "id": "totals", "label": "VAT summary, totals and bank", "keep_together": True, "margin": [12, 0, 0, 0], "blocks": [
            row([col([t("VAT summary", "label"),
                      {"type": "table", "id": "vat", "label": "VAT by rate", "each": "$rates", "as": "g", "sort_by": "g.key",
                       "header": {"style": ["th", {"color": "@soft_ink"}], "background": "@soft"}, "rows": {"padding": [2, 3]},
                       "grid": "rows", "grid_line": {"width": 0.3, "color": "@line"},
                       "columns": [{"header": "Rate", "cell": "{{ $rc ? 'Reverse charge' : (g.key | percent(0)) }}", "width": "1fr"},
                                   num_col("Net", "{{ sum(g.items, @.net) | number(2) }}", 70),
                                   num_col("VAT", "{{ sum(g.items, @.vat) | number(2) }}", 60)]},
                      p("{{ vat_note ?? 'Reverse charge: the customer accounts for the VAT.' }}", ["small", {"weight": "bold"}], when="$rc || vat_note != null", margin=[6, 0, 0, 0])], "1fr"),
                 summary([sline("Net", "{{ $net | currency(%s) }}" % cur),
                          sline("VAT", "{{ $vat | currency(%s) }}" % cur),
                          sline("Total due ({{ %s }})" % cur, "{{ $total | currency(%s) }}" % cur, None, "grand", True)])], gap=14),
            {"type": "rule", "line": {"width": 0.4, "color": "@line"}, "margin": [8, 0]},
            row([col([t("Pay by bank transfer", "label"),
                      t("{{ bank.account_name ?? seller.name }} · {{ bank.name }}"),
                      t("IBAN {{ bank.iban }}{{ bank.bic != null ? ' · BIC ' + bank.bic : '' }}"),
                      t("Sort code {{ bank.sort_code }} · Account {{ bank.account_number }}", when="bank.sort_code != null"),
                      t("Please quote {{ invoice.number }} as the reference.", "small")], "1fr"),
                 terms_block()], gap=14)]}]
    return tpl

# ---- 10: the GST tax invoice keeps its own body, gets the palette -----------

REPLACE_10 = {"#0e7490": "@accent", "#1f2328": "@ink", "#57606a": "@muted", "#6b7280": "@faint",
              "#d0d7de": "@line", "#f6f8fa": "@stripe", "#eaeef2": "@soft", "#1a7f37": "@good", "#cf222e": "@bad",
              "#ffffff": "@head_ink"}

def tokenise(node, key=None):
    if isinstance(node, dict):
        return {k: (node[k] if k in ("data", "colors", "themes") else tokenise(v, k)) for k, v in node.items()}
    if isinstance(node, list):
        return [tokenise(v, key) for v in node]
    if isinstance(node, str) and key in ("color", "background", "stripe") and node.lower() in REPLACE_10:
        return REPLACE_10[node.lower()]
    return node

def gst_invoice(old):
    """10-invoice: palette tokens, the shared themes and a banner header."""
    tpl = {}
    for k, v in old.items():
        if k in ("colors", "themes"):
            continue
        tpl[k] = v
        if k == "styles":
            tpl["colors"] = dict(COLORS)
            tpl["themes"] = themes_for()
    tpl = tokenise(tpl)
    tpl["styles"]["grand"]["color"] = "@highlight"
    # Table header: theme's header colours; HSN summary: the soft colours.
    for b in tpl["body"]:
        if b.get("id") == "items":
            b["header"]["background"] = "@head_bg"
        if b.get("id") == "hsn_summary":
            b["header"]["style"] = ["th", {"color": "@soft_ink"}]
    tpl["vars"] = {"banded": "false", **{k: v for k, v in tpl["vars"].items() if k != "banded"}}
    # Drop every seller header, ours (by id) and any older one (by label), so
    # running this again never stacks a second header on top.
    old_heads = ("Seller and title", "Seller and title (banner)", "Header", "Header (banner)")
    body = [b for b in tpl["body"]
            if b.get("id") not in ("head", "head_banner") and b.get("label") not in old_heads]
    tpl["body"] = header("Tax invoice", "{{ invoice.copy ?? 'Original for recipient' }}",
                         [("{{ seller.address | join(', ') }}", None),
                          ("GSTIN {{ seller.gstin }} · PAN {{ seller.pan }} · State {{ seller.state }} ({{ seller.state_code }})", None)],
                         title_width=150) + body
    return tpl

def write(folder, tpl):
    d = root / folder
    d.mkdir(exist_ok=True)
    (d / "template.json").write_text(json.dumps(tpl, indent=2, ensure_ascii=False) + "\n")

if __name__ == "__main__":
    ten = root / "10-invoice" / "template.json"
    write("10-invoice", gst_invoice(json.loads(ten.read_text())))
    write("15-service-invoice", service_invoice())
    write("16-proforma-invoice", proforma_invoice())
    write("17-export-invoice", export_invoice())
    write("18-credit-note", credit_note())
    write("19-retail-receipt", retail_receipt())
    write("20-vat-invoice", vat_invoice())
    print("wrote 10 and 15 to 20")
