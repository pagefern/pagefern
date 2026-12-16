---
layout: feature
feature_page: true
order: 45
title: Sign a PDF with a digital certificate and check signatures
description: >-
  Digitally sign PDFs with your .p12 or .pfx certificate (PAdES) and check the
  signatures already in a file. Free, open source and offline, for Windows, macOS
  and Linux.
permalink: /features/digital-signature-pdf/
eyebrow: Sign
h1: Sign with a certificate, and check signatures
crumb: Digital signatures
lede: >-
  A certificate signature proves who signed a PDF and shows if anything changed
  afterwards. Sign with the certificate file your organisation or a certificate authority
  gave you, and see at a glance whether the signatures in a file you received still hold.
summary: Sign with a .p12 or .pfx certificate and check the signatures in any PDF.
keywords: digital signature PDF, sign PDF with certificate, PAdES signature, sign PDF with pfx, sign PDF with p12, verify PDF signature, check PDF signature, PDF signature validation open source
covers:
  - Sign with a certificate
  - Check digital signatures
steps_title: How to sign with a certificate
steps:
  - Open the PDF and make any changes it needs first.
  - "Press **Sign**, then **Sign with a certificate…** in the pane (or the same button in the **Signed** tab of the sidebar)."
  - Choose your certificate file (.p12 or .pfx), type its password and press **Open certificate**.
  - Add a reason and a place if you like, and choose whether a signature box shows in a corner of the current page.
  - Press **Sign and save as…** and choose where the signed copy goes. It opens straight away with its signature checked.
faq:
  - q: What kind of certificate do I need?
    a: A certificate file with its private key, in PKCS#12 format (.p12 or .pfx), with an RSA or elliptic-curve (P-256 or P-384) key. Organisations and certificate authorities usually hand these out, and most can be exported from a system keychain.
  - q: Which signature standard is used?
    a: PAdES (ETSI.CAdES.detached) with SHA-256, or SHA-384 for P-384 keys. Adobe Acrobat, Foxit, poppler and other readers that check signatures can check it.
  - q: Why does another reader say the signer isn't trusted?
    a: Readers trust a signer whose certificate comes from an authority on their trusted list. A self-signed certificate, or one from your organisation's own authority, shows as valid but not trusted until the reader is told to trust it.
  - q: Does Pagefern check whether a certificate is trusted?
    a: Not yet. It checks that each signature matches its certificate and the file, says whether the certificate was valid when it signed and whether it is self-signed, and names who issued it. It doesn't compare certificates against a list of trusted authorities or check revocation.
  - q: Can I edit the file after signing it?
    a: Yes. Saving appends your changes to the end of the file, so the signature stays valid for the version it signed. Checking the file afterwards shows that it was added to after signing.
  - q: Does my certificate or password leave my computer?
    a: No. The certificate, its password and your document are never sent anywhere. The password is used to open the certificate and is not kept, and the certificate is not saved anywhere by the app.
  - q: Can I sign from the command line?
    a: "Yes: pe-cli sign in.pdf out.pdf --p12 cert.p12 signs a file, and pe-cli verify file.pdf lists its signatures and exits with an error when one no longer matches."
related:
  - /features/sign-pdf/
  - /features/save-signed-pdf/
  - /features/pdf-command-line-tool/
---
## Sign with your certificate

A certificate signature is different from a [picture of your signature]({{ '/features/sign-pdf/' | relative_url }}).
It seals the exact bytes of the document with your private key, so anyone can check
two things: that the certificate named in the file signed it, and that nothing in the
signed version has changed since.

{{ site.product_name }} signs with a PKCS#12 certificate file (.p12 or .pfx) holding an RSA or
elliptic-curve key. It writes a PAdES signature, the European and ISO standard for PDF
signatures, that Adobe Acrobat, Foxit, poppler and other readers check. The certificate
chain in the file is included, so a reader can follow it to the issuing authority.

You can show a small signature box in a corner of the page, with who signed, when, and
your reason and place, or leave the signature invisible. Your edits are saved into the
signed copy first, so the signature covers the document as you finished it.

## Check the signatures in a file you received

Open a signed PDF and {{ site.product_name }} checks each signature in the background. The
status bar shows that the file is signed, and the **Signed** tab in the sidebar lists every
signature with:

- who signed and who issued their certificate, or that it is self-signed
- when it was signed, and the reason and place given
- whether the file is exactly as it was signed, was added to after signing (for example
  by a later signature or a filled form), or was changed in the signed part
- a link to the page where the signature box is

If a signature no longer matches the file, the tab opens by itself and says so in red.

## Sign again, or add to a signed file

A file can carry several signatures, for example yours after a colleague's. Each new
signature and each later edit is appended to the file, so earlier signatures stay valid
for the version they signed.

## Good to know

- {{ site.product_name }} checks signatures against their certificates and the file. It doesn't
  yet check certificates against a list of trusted authorities, revocation lists or
  timestamps, so a reader such as Adobe Acrobat may report trust differently.
- Covering content saves the file in full, which breaks a signature that is already in
  it. Signing afterwards is fine.
- RSA-PSS signatures in received files are listed but can't be checked yet.
