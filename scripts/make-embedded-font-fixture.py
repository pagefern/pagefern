#!/usr/bin/env python3
"""Writes crates/pe-render/tests/fixtures/embedded-font.pdf: one page whose
first line is in an embedded subset of DejaVu Sans and second line in
Helvetica (not embedded). Needs reportlab and the DejaVu fonts."""
import sys
from reportlab.pdfgen import canvas
from reportlab.pdfbase import pdfmetrics
from reportlab.pdfbase.ttfonts import TTFont

out = sys.argv[1] if len(sys.argv) > 1 else "crates/pe-render/tests/fixtures/embedded-font.pdf"
pdfmetrics.registerFont(TTFont("DejaVuSans", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"))
c = canvas.Canvas(out, pagesize=(400, 200), invariant=1)
c.setFont("DejaVuSans", 14)
c.drawString(40, 140, "Invoice total: 1,250 INR")
c.setFont("Helvetica", 10)
c.drawString(40, 110, "Due on 15 January")
c.save()
