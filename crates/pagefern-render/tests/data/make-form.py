"""Makes form.pdf: a two-page fillable supplier form, the input for the
template-from-PDF test. Needs reportlab and pikepdf:

    python3 make-form.py form.pdf
"""
import sys
from reportlab.lib.pagesizes import A4
from reportlab.lib.colors import HexColor, black
from reportlab.pdfgen import canvas
import pikepdf

out = sys.argv[1]
tmp = out + ".tmp"
W, H = A4
teal = HexColor("#0e7490")
grey = HexColor("#57606a")

c = canvas.Canvas(tmp, pagesize=A4, invariant=1)
c.setTitle("Supplier registration form")
form = c.acroForm


def heading(y, text):
    c.setFillColor(teal)
    c.setFont("Helvetica-Bold", 11)
    c.drawString(48, y, text)
    c.setStrokeColor(teal)
    c.setLineWidth(0.8)
    c.line(48, y - 5, W - 48, y - 5)


def label(x, y, text):
    c.setFillColor(grey)
    c.setFont("Helvetica", 7.5)
    c.drawString(x, y, text.upper())


VALUES = {
    "supplier.name": "Vembanad Seafood Processors Pvt Ltd",
    "supplier.gstin": "32AAACV1234F1Z5",
    "supplier.pan": "AAACV1234F",
    "supplier.address": "Plot 14, Seafood Park, Aroor, Alappuzha, Kerala 688534",
    "contact.email": "accounts@vembanad.example",
    "bank.holder": "Vembanad Seafood Processors Pvt Ltd",
    "bank.branch": "Federal Bank, Aroor",
    "bank.ifsc": "FDRL0001234",
    "signed.date": "12 Dec 2026",
}


def text(name, x, y, w, h=20, tip=None, **kw):
    form.textfield(name=name, value=VALUES.get(name, ""), tooltip=tip or name, x=x, y=y, width=w, height=h, borderWidth=0.6,
                   borderColor=grey, fillColor=HexColor("#f6f8fa"), textColor=black, forceBorder=True,
                   fontName="Helvetica", fontSize=kw.pop("fontSize", 10), **kw)


def letterhead(page):
    c.setFillColor(teal)
    c.rect(0, H - 70, W, 70, stroke=0, fill=1)
    c.setFillColorRGB(1, 1, 1)
    c.setFont("Helvetica-Bold", 18)
    c.drawString(48, H - 42, "Malabar Cold Chain")
    c.setFont("Helvetica", 9)
    c.drawString(48, H - 58, "Supplier registration form")
    c.drawRightString(W - 48, H - 58, f"Page {page} of 2")


# Page 1.
letterhead(1)
heading(H - 105, "Business")
label(48, H - 128, "Registered name")
text("supplier.name", 48, H - 152, W - 96, tip="Registered business name")
label(48, H - 172, "GSTIN")
text("supplier.gstin", 48, H - 196, 240, maxlen=15, fieldFlags="comb", tip="GSTIN")
label(310, H - 172, "PAN")
text("supplier.pan", 310, H - 196, 160, maxlen=10, fieldFlags="comb", tip="PAN")
label(48, H - 216, "Address")
text("supplier.address", 48, H - 276, W - 96, h=56, fieldFlags="multiline", fontSize=9, tip="Registered address")
label(48, H - 296, "State")
form.choice(name="supplier.state", tooltip="State", value="Kerala", options=["Kerala", "Tamil Nadu", "Karnataka", "Goa", "Maharashtra"],
            x=48, y=H - 320, width=200, height=20, borderWidth=0.6, borderColor=grey, fillColor=HexColor("#f6f8fa"), fontName="Helvetica", fontSize=10,
            forceBorder=True)
label(270, H - 296, "Contact email")
text("contact.email", 270, H - 320, W - 318, tip="Contact email")

heading(H - 355, "Kind of supplier")
for i, (val, name) in enumerate([("cooperative", "Fishermen's cooperative"), ("processor", "Processor"), ("trader", "Trader")]):
    x = 48 + i * 170
    form.radio(name="supplier.kind", tooltip="Kind of supplier", value=val, selected=(val == "processor"), x=x, y=H - 385, size=12,
               buttonStyle="circle", borderColor=grey, fillColor=HexColor("#ffffff"), borderWidth=0.6, forceBorder=True)
    c.setFillColor(black)
    c.setFont("Helvetica", 9)
    c.drawString(x + 18, H - 382, name)

heading(H - 420, "Certificates held")
for i, (n, t) in enumerate([("cert.fssai", "FSSAI licence"), ("cert.haccp", "HACCP"), ("cert.mpeda", "MPEDA registration")]):
    x = 48 + i * 170
    form.checkbox(name=n, tooltip=t, x=x, y=H - 450, size=12, buttonStyle="check", borderColor=grey, fillColor=HexColor("#ffffff"),
                  borderWidth=0.6, forceBorder=True, checked=(n != "cert.mpeda"))
    c.setFillColor(black)
    c.setFont("Helvetica", 9)
    c.drawString(x + 18, H - 447, t)
c.showPage()

# Page 2.
letterhead(2)
heading(H - 105, "Bank account for payments")
label(48, H - 128, "Account holder")
text("bank.holder", 48, H - 152, W - 96, tip="Account holder")
label(48, H - 172, "Bank and branch")
text("bank.branch", 48, H - 196, 300, tip="Bank and branch")
label(370, H - 172, "IFSC")
text("bank.ifsc", 370, H - 196, W - 418, maxlen=11, fieldFlags="comb", tip="IFSC")
heading(H - 235, "Declaration")
c.setFillColor(black)
c.setFont("Helvetica", 9)
y = H - 258
for line in ["I confirm that the details above are correct and that I will tell Malabar Cold Chain",
             "in writing if any of them change."]:
    c.drawString(48, y, line)
    y -= 13
label(48, H - 300, "Date")
text("signed.date", 48, H - 324, 140, tip="Date")
label(220, H - 300, "Signature")
c.setStrokeColor(grey)
c.rect(220, H - 376, 220, 70, stroke=1, fill=0)
c.showPage()
c.save()

# reportlab makes no signature fields: add an empty one over the box.
pdf = pikepdf.open(tmp)
page = pdf.pages[1]
sig = pdf.make_indirect(pikepdf.Dictionary(Type=pikepdf.Name.Annot, Subtype=pikepdf.Name.Widget, FT=pikepdf.Name.Sig,
                                           T=pikepdf.String("signed.by"), Rect=[220, H - 376, 440, H - 306], F=4, P=page.obj))
page.obj.Annots.append(sig)
pdf.Root.AcroForm.Fields.append(sig)
pdf.save(out, deterministic_id=True, compress_streams=True)
import os
os.remove(tmp)
