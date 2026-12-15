#!/usr/bin/env python3
"""Makes a digitally signed copy of a sample PDF, for checking that pdfeditor's
incremental save keeps signatures valid.

Usage: make-signed-fixture.py <input.pdf from `pe-cli sample`> <output.pdf>

Needs the `openssl` command. It creates a throwaway self-signed certificate,
so validators report the signature as valid but the signer as untrusted.
The input must be a classic-xref file such as `pe-cli sample` writes; this
is a test fixture tool, not a general signer.
"""
import re
import subprocess
import sys
import tempfile
from pathlib import Path

SIG_HEX = 16384  # room for the DER signature, in hex digits


def main(src: Path, dst: Path) -> None:
    data = src.read_bytes()
    size = int(re.search(rb"/Size (\d+)", data[data.rindex(b"trailer"):]).group(1))
    startxref = int(re.findall(rb"startxref\s+(\d+)", data)[-1])
    page = re.search(rb"\n5 0 obj\n(<<.*?>>)\nendobj", data, re.S).group(1)
    catalog = re.search(rb"\n1 0 obj\n(<<.*?>>)\nendobj", data, re.S).group(1)

    sig, widget = size, size + 1
    page = re.sub(rb"/Annots \[", f"/Annots [{widget} 0 R ".encode(), page, count=1)
    catalog = catalog[:-2] + f" /AcroForm << /Fields [{widget} 0 R] /SigFlags 3 >> >>".encode()
    placeholder = b"/ByteRange [0 0000000000 0000000000 0000000000]"
    objs = {
        1: catalog,
        5: page,
        sig: b"<< /Type /Sig /Filter /Adobe.PPKLite /SubFilter /adbe.pkcs7.detached "
        + placeholder
        + b" /Contents <" + b"0" * SIG_HEX + b"> /M (D:20261215000000Z) /Name (pdfeditor test) >>",
        widget: f"<< /Type /Annot /Subtype /Widget /FT /Sig /T (Signature1) /V {sig} 0 R "
        f"/Rect [0 0 0 0] /F 132 /P 5 0 R >>".encode(),
    }

    out = bytearray(data)
    if not out.endswith(b"\n"):
        out += b"\n"
    offsets = {}
    for num in sorted(objs):
        offsets[num] = len(out)
        out += f"{num} 0 obj\n".encode() + objs[num] + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n"
    for num in sorted(objs):
        out += f"{num} 1\n{offsets[num]:010d} 00000 n \n".encode()
    out += f"trailer\n<< /Size {size + 2} /Root 1 0 R /Prev {startxref} >>\nstartxref\n{xref}\n%%EOF\n".encode()

    # Fill in the byte range around the /Contents hex string, then sign it.
    start = out.index(b"/Contents <", offsets[sig]) + len(b"/Contents ")
    end = start + SIG_HEX + 2
    br = f"/ByteRange [0 {start:010d} {end:010d} {len(out) - end:010d}]".encode()
    assert len(br) == len(placeholder)
    pos = out.index(placeholder)
    out[pos:pos + len(placeholder)] = br
    signed = bytes(out[:start]) + bytes(out[end:])

    with tempfile.TemporaryDirectory() as tmp:
        t = Path(tmp)
        subprocess.run(
            ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "3650",
             "-subj", "/CN=pdfeditor test signer", "-keyout", t / "key.pem", "-out", t / "cert.pem"],
            check=True, capture_output=True,
        )
        (t / "data").write_bytes(signed)
        subprocess.run(
            ["openssl", "cms", "-sign", "-binary", "-md", "sha256", "-outform", "DER", "-nosmimecap",
             "-signer", t / "cert.pem", "-inkey", t / "key.pem", "-in", t / "data", "-out", t / "sig.der"],
            check=True, capture_output=True,
        )
        der = (t / "sig.der").read_bytes().hex().encode()
    assert len(der) <= SIG_HEX, "signature does not fit"
    out[start + 1:start + 1 + len(der)] = der
    dst.write_bytes(bytes(out))


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    main(Path(sys.argv[1]), Path(sys.argv[2]))
