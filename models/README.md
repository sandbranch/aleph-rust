# granite-97m-w8e4.emb

The embedding model behind search by meaning and Related, packed so that it takes little memory.

- **The original model:** [ibm-granite/granite-embedding-97m-multilingual-r2](https://huggingface.co/ibm-granite/granite-embedding-97m-multilingual-r2), by IBM, under the Apache License 2.0.
- **What this is made from:** Aleph's weight-only build of it, [macedotavares/aleph-models](https://github.com/macedotavares/aleph-models), SHA-256 `d25dda0eaaf14c852ae86b3dc6e0348c26e7816b5ceddf163aa5b9acf491dfa4`, itself made from the ONNX build of [onnx-community](https://huggingface.co/onnx-community/granite-embedding-97m-multilingual-r2-ONNX). The tokenizer is pruned from OpenAI's GPT-OSS tokenizer, under the Apache License 2.0.
- **What was changed:** `tools/slim_model.py` moves the word table out of the ONNX graph, stores the table's scales as 16-bit floats instead of 32-bit, and writes the tokenizer's merges as sorted numbers instead of JSON. No training, no other rounding.
- **What it answers:** the same words, and vectors with a cosine of 1.0000 to the original's, on the 21 texts of `crates/aleph-meaning/tests/meanings.json` (ten languages, code, emoji).
- **The file:** 75,171,892 bytes, SHA-256 `9bd0737cb1128676dfc3a08780a75f7dc9aa41cf05c9f45d0795b213a1d32f47`. A release asset (`model-1`), not kept in git.

| | This file, in Rust |
|---|---|
| On disk | 75.2 MB |
| Memory with the model open | 63 MB |
| Memory after one text | 72 MB |

Memory is Linux's PSS of a process doing only this, one run each on one computer.

License: Apache License 2.0, in [LICENSE](LICENSE).
