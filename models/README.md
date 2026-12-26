# granite-97m-w4c.emb

The embedding model behind search by meaning and Related, packed so that it is small to fetch and takes little memory.

- **The original model:** [ibm-granite/granite-embedding-97m-multilingual-r2](https://huggingface.co/ibm-granite/granite-embedding-97m-multilingual-r2), by IBM, under the Apache License 2.0. Aleph uses it too.
- **What this is made from:** the 32-bit ONNX build of it by [onnx-community](https://huggingface.co/onnx-community/granite-embedding-97m-multilingual-r2-ONNX), `onnx/model.onnx`, SHA-256 `68e592b160673d30250824c1116bc6ab33f70efb22b97c9e1d7ce1e69c1c9d70`, and the `tokenizer.json` Aleph ships with it. The tokenizer is pruned from OpenAI's GPT-OSS tokenizer, under the Apache License 2.0.
- **What was changed**, by `tools/slim_model.py`, with no training:
  - The word table leaves the graph. Each word's 384 numbers are cut in pieces, and each piece is written as one byte: which of 256 stand-ins is nearest to it. The first 40,000 words have pieces of two numbers, the others of four.
  - The network's weights are rounded to 4 bits.
  - The tokenizer's merges are sorted numbers instead of JSON.
- **The file:** 44,455,284 bytes, SHA-256 `622878cd835e33f5d578fa6e99d9c1bc2355c6b0cacc7e6ed301dfbe67622dbb`. A release asset (`model-2`), not kept in git.

| | The first packing (`model-1`) | This file |
|---|---|---|
| On disk | 75.2 MB | 44.5 MB |
| Memory after one text | 72 MB | 64 MB |

Memory is Linux's PSS of a process doing only this, on one computer.

## What the rounding costs

nDCG@10, out of 100: how high the right text comes among all of them.

| | This file |
|---|---|
| [Belebele](https://github.com/facebookresearch/belebele), a question and its passage, in English, Swedish, Portuguese, Hindi, Japanese and Arabic | 85.4 |

A coarser table still, 1.9 MB smaller, got 84.8 there, and 56.9 on small sets of MS MARCO, Natural Questions and Quora in English and Swedish. This file wasn't run on those. The sets were only measured with; none of their text is here.

The vectors have a cosine of 0.956 to 0.990 to the original's on the 21 texts of `crates/aleph-meaning/tests/meanings.json` (ten languages, code, emoji), and the words are the same.

License: Apache License 2.0, in [LICENSE](LICENSE).
