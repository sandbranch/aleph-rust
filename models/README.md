# bekko-a25m-w4.emb

The embedding model behind search by meaning, Related and Trails, packed so that it is small to fetch and takes little memory.

- **The original model:** [bekko-embedding-v1-a25m](https://huggingface.co/hotchpotch/bekko-embedding-v1-a25m), by Yuichi Tateno (hotchpotch), under the MIT License. It was made from [mmBERT-small](https://huggingface.co/jhu-clsp/mmBERT-small), by JHU-CLSP, under the MIT License. How it was trained is in [its paper](https://arxiv.org/abs/2607.25180).
- **What this is made from:** its `onnx/model_fp32_not_recommended.onnx`, SHA-256 `ce76a9f8767ea73d6805be7ab45deec4cb595f3aeb81e1851fec99242a189e79`, and its `tokenizer.json`, SHA-256 `8bd47075711f75a143d1b78e01a41cc65c1c591b00d3cfeffc23db07adce1392`. The list of words in that is the one of Google's [Gemma 2 tokenizer](https://github.com/google/gemma_pytorch), under the Apache License 2.0: of 256,000 entries one is spelled differently.
- **What was changed**, by `tools/slim_model.py`, with no training:
  - The word table leaves the graph. Each word's 384 numbers are cut in pieces, and each piece is written as one byte: which of 256 stand-ins is nearest to it. The first 60,000 words have pieces of three numbers, the others of six.
  - The network's weights are rounded to 4 bits.
  - The tokenizer is its words in order, 3.5 MB, instead of 34 MB of JSON. It read 11,029 texts as the original does, odd ones on purpose among them, with no difference.
- **The file:** 40,867,608 bytes, SHA-256 `b3099c32e40ecc494dc3361bb523ea92d83f9b0b85fa2cd53d26b6a0e8ffb045`. A release asset (`model-3`), not kept in git.

Aleph uses [granite-embedding-97m-multilingual-r2](https://huggingface.co/ibm-granite/granite-embedding-97m-multilingual-r2), by IBM, and so did aleph-rust before 0.3.4 (`model-1`, `model-2`).

| | Granite, packed (`model-2`) | This file |
|---|---|---|
| On disk | 44.5 MB | 40.9 MB |
| Memory after one text | 64 MB | 61 MB |

Memory is Linux's PSS of a process doing only this, on one computer.

## How well it finds

nDCG@10, out of 100: how high the right text comes among all of them.

| | `model-2` | This file |
|---|---|---|
| [Belebele](https://github.com/facebookresearch/belebele), a question and its passage, in English, Swedish, Portuguese, Hindi, Japanese and Arabic | 85.4 | 89.4 |
| Small sets of MS MARCO, Natural Questions and Quora: in English, in Swedish, and asked in Swedish of English texts | 56.7 | 62.5 |

The sets were only measured with; none of their text is here.

The vectors have a cosine of 0.83 to 0.97 to the original's on the 23 texts of `crates/aleph-meaning/tests/meanings.json` (ten languages, code, emoji), 0.92 on average. Short texts with rare words lose the most.

## How near is near

Related and Trails list only what is nearer than a limit. Aleph's is 0.88, for the model it uses. This one spreads its texts otherwise, so the limit was measured again, with short rows, whole texts, and pages with rows under them, in twelve languages. The limit that lets as many unrelated ones through is between 0.50 and 0.61, by which of those is measured. It is set to **0.55**. There, a page's own text in another language is let through in 88 of 100 cases, and a row's in 91.

License: MIT, and Apache License 2.0 for the list of words, both in [LICENSE](LICENSE).
