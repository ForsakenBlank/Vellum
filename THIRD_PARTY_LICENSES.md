# Third party licences

What Vellum downloads or loads that other people made, under which licence, and whether that licence lets Vellum ship it in an app that may be sold. Step 18b adds the Rust and npm dependencies; this file starts with the AI runtime and models (step 7a).

Checked on 2026-12-16 against each project's own `LICENSE` file or model card. Licences change, so check again before each release.

## How to read this

- **Ships** means the licence allows commercial use and redistribution. Vellum never bundles model files in the installer: they download on first use, from the pinned URL in `crates/vellum-ai/src/registry.rs`, and are checked against their sha256. Shipping still matters, because Vellum fetches and runs them for the user.
- **Does not ship** means the licence forbids commercial use (or makes it unsafe), so the model is not in the registry. A replacement is named.
- Only MIT, Apache-2.0, BSD-2-Clause and BSD-3-Clause models are allowed in the registry. A test (`every_model_is_well_formed_and_can_ship`) fails if any other licence is added.
- **Training data** is a separate question from the licence of the weights. Several models below were trained on datasets released for research (FFHQ, Places365, DUTS and others). The weights' own licences allow commercial use, and that is the common reading, but it has not been settled in court. Get a legal review before a commercial release.

## Runtime

| Component | Licence | Ships | Notes |
|---|---|---|---|
| ONNX Runtime (Microsoft) | MIT | Yes | Loaded at run time from a library file. The DirectML build (Windows) and CoreML build (macOS) are MIT too. The CUDA build links NVIDIA's CUDA and cuDNN libraries, whose EULAs allow redistribution of their runtime files with an app; step 18a decides whether to ship them or offer them as an extra download. |
| `ort` crate (pyke) | MIT OR Apache-2.0 | Yes | Rust bindings, compiled in. |

## Models in the registry

| Model | Used for (step) | Licence of the weights | Ships | Source of the file | Notes |
|---|---|---|---|---|---|
| BiRefNet (general) | Remove background (7b) | MIT ([LICENSE](https://github.com/ZhengPeng7/BiRefNet/blob/main/LICENSE)) | Yes | [onnx-community/BiRefNet-ONNX](https://huggingface.co/onnx-community/BiRefNet-ONNX) | Best edges and hair. 973 MB. |
| BiRefNet Lite | Remove background (7b) | MIT | Yes | [onnx-community/BiRefNet_lite-ONNX](https://huggingface.co/onnx-community/BiRefNet_lite-ONNX) | 224 MB, much faster on the processor. |
| Segment Anything 2.1, tiny | Click to select, Smart Select (7c) | Apache-2.0 ([LICENSE](https://github.com/facebookresearch/sam2/blob/main/LICENSE)) | Yes | [onnx-community/sam2.1-hiera-tiny-ONNX](https://huggingface.co/onnx-community/sam2.1-hiera-tiny-ONNX) | Encoder and decoder, each with its weights in a separate `.onnx_data` file. 155 MB together. |
| LaMa (big-lama) | Object remover (7e) | Apache-2.0 ([LICENSE](https://github.com/advimman/lama/blob/main/LICENSE)) | Yes | [Carve/LaMa-ONNX](https://huggingface.co/Carve/LaMa-ONNX) (`lama_fp32.onnx`) | Fixed 512 by 512 input, so the object remover works in windows. Trained on Places365, whose terms are for research and education (see "Training data"). |
| Real-ESRGAN x4plus | Upscale, Best detail (7e) | BSD-3-Clause ([LICENSE](https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE)) | Yes | [julienkay/Real-ESRGAN-onnx](https://huggingface.co/julienkay/Real-ESRGAN-onnx) | Weights stored as float16, computes in float32, any input size. 34 MB. |
| Real-ESRGAN General x4v3 | Upscale (the default, Faster) and Reduce noise (7e) | BSD-3-Clause | Yes | same | 2.4 MB, fast on the processor. |
| GFPGAN 1.4 | Face restore (7e) | Apache-2.0 ([LICENSE](https://github.com/TencentARC/GFPGAN/blob/master/LICENSE)) | Yes, with a caution | [facefusion/models-3.0.0](https://huggingface.co/facefusion/models-3.0.0) | GFPGAN's LICENSE lists third party code, including StyleGAN2 code under NVIDIA's non-commercial licence. Version 1.4 uses the "clean" architecture without NVIDIA's CUDA extensions, and the ONNX file holds the network's weights, not that code. It was trained on FFHQ (CC BY-NC-SA 4.0 images). If a legal review rejects it, use RestoreFormer++ (Apache-2.0, `restoreformer_plus_plus.onnx` in the same repository). |
| YuNet (2023mar) | Find faces (7d, 7e) | MIT ([LICENSE](https://huggingface.co/opencv/face_detection_yunet/blob/main/LICENSE)) | Yes | [opencv/face_detection_yunet](https://huggingface.co/opencv/face_detection_yunet) | 0.2 MB. |
| 2DFAN-4 | 68 face landmarks for face aware liquify (7d) and Restore faces (7e) | BSD-3-Clause ([face-alignment LICENSE](https://github.com/1adrianb/face-alignment/blob/master/LICENSE)) | Yes | [facefusion/models-3.0.0](https://huggingface.co/facefusion/models-3.0.0) | |
| DDColor | Colourise (7f) | Apache-2.0 ([LICENSE](https://github.com/piddnad/DDColor/blob/master/LICENSE)) | Yes | [facefusion/models-3.0.0](https://huggingface.co/facefusion/models-3.0.0) | Natural colours, 980 MB. |
| DeOldify (artistic) | Colourise (7f) | MIT ([LICENSE](https://github.com/jantic/DeOldify/blob/master/LICENSE)) | Yes | [facefusion/models-3.0.0](https://huggingface.co/facefusion/models-3.0.0) | DeOldify's README says its own trained models are MIT too. 255 MB, bolder colours. |
| Depth Anything V2, small | Depth map for portrait blur (7f) | Apache-2.0 ([model card](https://huggingface.co/depth-anything/Depth-Anything-V2-Small)) | Yes | [onnx-community/depth-anything-v2-small](https://huggingface.co/onnx-community/depth-anything-v2-small) | Only the small model; see Base and Large below. |
| PP-OCRv5 detection | Find text (7f) | Apache-2.0 ([LICENSE](https://github.com/PaddlePaddle/PaddleOCR/blob/main/LICENSE)) | Yes | [monkt/paddleocr-onnx](https://huggingface.co/monkt/paddleocr-onnx) | |
| PP-OCRv5 English and Latin recognition | Read text (7f) | Apache-2.0 | Yes | same | Each with its character list (`dict.txt`). Other languages in the same repository can be added the same way. |

## Checked and left out

| Model | Licence | Why it cannot ship | Use instead |
|---|---|---|---|
| CodeFormer | S-Lab License 1.0 | Allows redistribution and use for non-commercial purposes only. | GFPGAN 1.4 (in the registry), or RestoreFormer++ (Apache-2.0). |
| Depth Anything V2 Base, Large, Giant | CC-BY-NC-4.0 | Non-commercial only. Only Small is Apache-2.0. | Depth Anything V2 Small (in the registry). |
| BRIA RMBG 1.4 and 2.0 | Bria model licence (source available) | Free for non-commercial use only; commercial use needs a paid agreement with Bria. Often suggested for background removal. | BiRefNet (MIT, in the registry). |
| InsightFace models (SCRFD, RetinaFace 10G, ArcFace) | Weights for non-commercial research only | Non-commercial only. Many face tools use them for face finding. | YuNet (MIT) for faces, 2DFAN-4 (BSD-3-Clause) for landmarks. |
| YOLOv8 face (`yoloface_8n`) | AGPL-3.0 (Ultralytics) | AGPL would require releasing Vellum's source under the AGPL. | YuNet. |
| U²-Net | Apache-2.0 | It can ship, but BiRefNet is clearly better at the same task, so it is not listed. Keep as an option if a much smaller remover is needed (u2netp is 4.7 MB). | |

## Hosting

Four registry files (GFPGAN 1.4, 2DFAN-4, DDColor and DeOldify) come from the `facefusion/models-3.0.0` repository on Hugging Face. That repository is a mirror of ONNX conversions and states no licence of its own; the licence of each file is the licence of the original weights, listed above. FaceFusion's own code is under OpenRAIL-AS, which does not cover these files. The URLs pin a commit and the sha256 is checked, so a changed file cannot slip in, but a deleted file would break the download. Before release, mirror every registry file to a host Vellum controls, keep the same hashes, and update the URLs.

All other files come from repositories that state the licence of the files they host (onnx-community, Carve, julienkay, opencv, monkt).
