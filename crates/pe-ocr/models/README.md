# Text recognition models

These files are built into Pagefern (`include_bytes!` in `src/lib.rs`), so reading a scan
needs no download and works offline.

| File | What it is | SHA-256 |
|---|---|---|
| `det.onnx` | PP-OCRv4 mobile text detection (DBNet), finds lines of text | `d2a7720d45a54257208b1e13e36a8479894cb74155a5efe29462512d42f49da9` |
| `rec.onnx` | PP-OCRv4 mobile text recognition (SVTR, CTC), reads a line | `48fc40f24f6d2a207a2b1091d3437eb3cc3eb6b676dc3ef9c37384005483683b` |
| `keys.txt` | The recognition model's 6623 characters, one per line, in class order (the blank and the space are added in code) | `a1c84d9bdb9ab29043c58896224d32941783eb821629618416dcb08f12886492` |

## Where they come from

The models are PaddleOCR's PP-OCRv4 mobile models (<https://github.com/PaddlePaddle/PaddleOCR>),
converted to ONNX by the RapidOCR project (<https://github.com/RapidAI/RapidOCR>). They were
taken from the Python package `rapidocr_onnxruntime` 1.4.4 on PyPI, wheel
`rapidocr_onnxruntime-1.4.4-py3-none-any.whl` (SHA-256
`971d7d5f223a7a808662229df1ef69893809d8457d834e6373d3854bc1782cbf`):

- `rapidocr_onnxruntime/models/ch_PP-OCRv4_det_infer.onnx` → `det.onnx`
- `rapidocr_onnxruntime/models/ch_PP-OCRv4_rec_infer.onnx` → `rec.onnx`
- `keys.txt` is the `character` entry of `rec.onnx`'s own metadata, one character per line.

## Licence

PaddleOCR and its models are licensed under the Apache License 2.0, and so is RapidOCR. A copy
of the licence is in `LICENSE-APACHE` at the root of this repository.
