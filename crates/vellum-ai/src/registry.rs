//! every model vellum can download: where it comes from, how big it is, its checksum, its
//! licence and what it is for.
//!
//! urls pin a commit of the hosting repository, so a file can never change under its
//! checksum. sizes and sha256 values were read from the host's file listing when the entry
//! was added. only models whose licence allows shipping in a commercial app are listed
//! here; `THIRD_PARTY_LICENSES.md` records the ones that were checked and left out.

use serde::Serialize;
use ts_rs::TS;

/// what a model does, so a tool can ask for "the background remover" rather than a name
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, rename = "ModelTask")]
pub enum Task {
    RemoveBackground,
    ClickSelect,
    RemoveObject,
    Upscale,
    RestoreFace,
    FindFaces,
    FaceLandmarks,
    Colourise,
    Depth,
    FindText,
    ReadText,
}

/// one file of a model. most models are one file; some keep their weights beside the
/// graph, and those files must sit next to each other under these names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelFile {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    /// lowercase hex
    pub sha256: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Licence {
    /// the spdx id
    pub spdx: &'static str,
    /// where the licence of the weights is stated
    pub url: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelSpec {
    /// stable id, also the folder name on disk
    pub id: &'static str,
    pub name: &'static str,
    /// what it is for, in plain words for the settings page
    pub purpose: &'static str,
    pub task: Task,
    /// the plan step that first uses it
    pub step: &'static str,
    /// the one a tool uses for its task unless it asks for another
    pub default_for_task: bool,
    pub files: &'static [ModelFile],
    pub licence: Licence,
    /// the page the files come from
    pub source: &'static str,
}

impl ModelSpec {
    /// the download size of all files
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }

    /// the file a session opens: the first one
    pub fn main_file(&self) -> &'static ModelFile {
        &self.files[0]
    }
}

/// licences that let vellum ship and sell an app that downloads and runs the model
pub const SHIPPABLE_LICENCES: &[&str] = &["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause"];

const MIT: &str = "MIT";
const APACHE: &str = "Apache-2.0";
const BSD3: &str = "BSD-3-Clause";

/// every model in the registry
pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        id: "birefnet",
        name: "BiRefNet",
        purpose: "Removes backgrounds with the cleanest edges, hair included. Large and slower.",
        task: Task::RemoveBackground,
        step: "7b",
        default_for_task: true,
        files: &[ModelFile {
            name: "model.onnx",
            url: "https://huggingface.co/onnx-community/BiRefNet-ONNX/resolve/534d3c82d3bb8b2f0867db6dfbc3a525b8e42f67/onnx/model.onnx",
            size: 972_666_916,
            sha256: "58f621f00f5d756097615970a88a791584600dcf7c45b18a0a6267535a1ebd3c",
        }],
        licence: Licence {
            spdx: MIT,
            url: "https://github.com/ZhengPeng7/BiRefNet/blob/main/LICENSE",
        },
        source: "https://huggingface.co/onnx-community/BiRefNet-ONNX",
    },
    ModelSpec {
        id: "birefnet-lite",
        name: "BiRefNet Lite",
        purpose: "Removes backgrounds in a bit over half the time BiRefNet takes, with softer hair.",
        task: Task::RemoveBackground,
        step: "7b",
        default_for_task: false,
        files: &[ModelFile {
            name: "model.onnx",
            url: "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/de15b22ba131738a16dff04aab8bdf8dc32e3ac1/onnx/model.onnx",
            size: 224_005_088,
            sha256: "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333",
        }],
        licence: Licence {
            spdx: MIT,
            url: "https://github.com/ZhengPeng7/BiRefNet/blob/main/LICENSE",
        },
        source: "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX",
    },
    ModelSpec {
        id: "sam2.1-tiny",
        name: "Segment Anything 2.1 (tiny)",
        purpose: "Picks the object you click, for Smart Select and click to keep or remove.",
        task: Task::ClickSelect,
        step: "7c",
        default_for_task: true,
        files: &[
            ModelFile {
                name: "vision_encoder.onnx",
                url: "https://huggingface.co/onnx-community/sam2.1-hiera-tiny-ONNX/resolve/b9034919d2d898944252ac8984061e0efa48ed21/onnx/vision_encoder.onnx",
                size: 354_238,
                sha256: "4f30aacd3aaefbca81a0b7fe4c1fc96345570ea0a6f80ced599493d1b3be2e8c",
            },
            ModelFile {
                name: "vision_encoder.onnx_data",
                url: "https://huggingface.co/onnx-community/sam2.1-hiera-tiny-ONNX/resolve/b9034919d2d898944252ac8984061e0efa48ed21/onnx/vision_encoder.onnx_data",
                size: 134_084_864,
                sha256: "e83df9866a5afe68ea7f0f721f18f65137fc3acbf0da1c74e946d363e09c69cc",
            },
            ModelFile {
                name: "prompt_encoder_mask_decoder.onnx",
                url: "https://huggingface.co/onnx-community/sam2.1-hiera-tiny-ONNX/resolve/b9034919d2d898944252ac8984061e0efa48ed21/onnx/prompt_encoder_mask_decoder.onnx",
                size: 213_114,
                sha256: "874414704c5d686db7d206a35f6e15d26563d50c8c4468fccc6739bd7e491dcf",
            },
            ModelFile {
                name: "prompt_encoder_mask_decoder.onnx_data",
                url: "https://huggingface.co/onnx-community/sam2.1-hiera-tiny-ONNX/resolve/b9034919d2d898944252ac8984061e0efa48ed21/onnx/prompt_encoder_mask_decoder.onnx_data",
                size: 20_958_208,
                sha256: "e9874d900dd4134ed60eab1e97910327c2419e0b2954485d8fd6e7f1a1470f47",
            },
        ],
        licence: Licence {
            spdx: APACHE,
            url: "https://github.com/facebookresearch/sam2/blob/main/LICENSE",
        },
        source: "https://huggingface.co/onnx-community/sam2.1-hiera-tiny-ONNX",
    },
    ModelSpec {
        id: "lama",
        name: "LaMa",
        purpose: "Fills in what you paint over, for the object remover.",
        task: Task::RemoveObject,
        step: "7e",
        default_for_task: true,
        files: &[ModelFile {
            name: "lama_fp32.onnx",
            url: "https://huggingface.co/Carve/LaMa-ONNX/resolve/c3c0c9e468934d62e79c329e35d82dd09ff8c444/lama_fp32.onnx",
            size: 208_044_816,
            sha256: "1faef5301d78db7dda502fe59966957ec4b79dd64e16f03ed96913c7a4eb68d6",
        }],
        licence: Licence {
            spdx: APACHE,
            url: "https://github.com/advimman/lama/blob/main/LICENSE",
        },
        source: "https://huggingface.co/Carve/LaMa-ONNX",
    },
    ModelSpec {
        id: "real-esrgan-x4plus",
        name: "Real-ESRGAN x4plus",
        purpose: "Makes photos two or four times bigger with real detail.",
        task: Task::Upscale,
        step: "7e",
        default_for_task: true,
        files: &[ModelFile {
            name: "RealESRGAN_x4plus.onnx",
            url: "https://huggingface.co/julienkay/Real-ESRGAN-onnx/resolve/1ce5efdac214aba21df96f678ccbb8f823c4ab56/onnx/RealESRGAN_x4plus.onnx",
            size: 33_732_421,
            sha256: "249541812cd304f157c230e5019e2710c3ae91204e7f5bb292cd792b4a44cd0d",
        }],
        licence: Licence {
            spdx: BSD3,
            url: "https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE",
        },
        source: "https://huggingface.co/julienkay/Real-ESRGAN-onnx",
    },
    ModelSpec {
        id: "real-esrgan-general",
        name: "Real-ESRGAN General x4v3",
        purpose: "Upscales quickly, and reduces noise. Small, good on the processor.",
        task: Task::Upscale,
        step: "7e",
        default_for_task: false,
        files: &[ModelFile {
            name: "realesr-general-x4v3.onnx",
            url: "https://huggingface.co/julienkay/Real-ESRGAN-onnx/resolve/1ce5efdac214aba21df96f678ccbb8f823c4ab56/onnx/realesr-general-x4v3.onnx",
            size: 2_452_487,
            sha256: "2320f29a244ab02758a81283d627d9d86f4f7621da18f3ff51f48ceff4856a8a",
        }],
        licence: Licence {
            spdx: BSD3,
            url: "https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE",
        },
        source: "https://huggingface.co/julienkay/Real-ESRGAN-onnx",
    },
    ModelSpec {
        id: "gfpgan-1.4",
        name: "GFPGAN 1.4",
        purpose: "Restores blurry or damaged faces.",
        task: Task::RestoreFace,
        step: "7e",
        default_for_task: true,
        files: &[ModelFile {
            name: "gfpgan_1.4.onnx",
            url: "https://huggingface.co/facefusion/models-3.0.0/resolve/728b9659bd9691bf32cbf7f61af478d94b7ba81e/gfpgan_1.4.onnx",
            size: 340_299_087,
            sha256: "accc4757b26bdb89b32b4d3500d4f79c9dff97c1dd7c7104bf9dcb95e3311385",
        }],
        licence: Licence {
            spdx: APACHE,
            url: "https://github.com/TencentARC/GFPGAN/blob/master/LICENSE",
        },
        source: "https://huggingface.co/facefusion/models-3.0.0",
    },
    ModelSpec {
        id: "yunet",
        name: "YuNet",
        purpose: "Finds faces, for face restore and face aware liquify.",
        task: Task::FindFaces,
        step: "7d",
        default_for_task: true,
        files: &[ModelFile {
            name: "face_detection_yunet_2023mar.onnx",
            url: "https://huggingface.co/opencv/face_detection_yunet/resolve/3cc26e7f1014a5ee5d74a42acee58bafc9d0a310/face_detection_yunet_2023mar.onnx",
            size: 232_589,
            sha256: "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
        }],
        licence: Licence {
            spdx: MIT,
            url: "https://huggingface.co/opencv/face_detection_yunet/blob/main/LICENSE",
        },
        source: "https://huggingface.co/opencv/face_detection_yunet",
    },
    ModelSpec {
        id: "2dfan4",
        name: "2DFAN-4",
        purpose: "Finds 68 points on a face (eyes, nose, mouth, jaw), for face restore and face aware liquify.",
        task: Task::FaceLandmarks,
        step: "7d",
        default_for_task: true,
        files: &[ModelFile {
            name: "2dfan4.onnx",
            url: "https://huggingface.co/facefusion/models-3.0.0/resolve/728b9659bd9691bf32cbf7f61af478d94b7ba81e/2dfan4.onnx",
            size: 97_904_803,
            sha256: "678c6fa539d52335a31c980feefdf4a6e02d781d83dce00af8a894f114557285",
        }],
        licence: Licence {
            spdx: BSD3,
            url: "https://github.com/1adrianb/face-alignment/blob/master/LICENSE",
        },
        source: "https://huggingface.co/facefusion/models-3.0.0",
    },
    ModelSpec {
        id: "ddcolor",
        name: "DDColor",
        purpose: "Colourises black and white photos with natural colours. Large.",
        task: Task::Colourise,
        step: "7f",
        default_for_task: true,
        files: &[ModelFile {
            name: "ddcolor.onnx",
            url: "https://huggingface.co/facefusion/models-3.0.0/resolve/728b9659bd9691bf32cbf7f61af478d94b7ba81e/ddcolor.onnx",
            size: 980_103_562,
            sha256: "dd6156f056d0690891ef35f9ee87176d4d976ab19bbd36e57d18e841e064d797",
        }],
        licence: Licence {
            spdx: APACHE,
            url: "https://github.com/piddnad/DDColor/blob/master/LICENSE",
        },
        source: "https://huggingface.co/facefusion/models-3.0.0",
    },
    ModelSpec {
        id: "deoldify-artistic",
        name: "DeOldify (artistic)",
        purpose: "Colourises black and white photos with bolder colours. A quarter of DDColor's size.",
        task: Task::Colourise,
        step: "7f",
        default_for_task: false,
        files: &[ModelFile {
            name: "deoldify_artistic.onnx",
            url: "https://huggingface.co/facefusion/models-3.0.0/resolve/728b9659bd9691bf32cbf7f61af478d94b7ba81e/deoldify_artistic.onnx",
            size: 255_044_725,
            sha256: "9ac296cf05fecbdb604f50211f632b722402bc1f9a96ee5a8987b01c0c3c688f",
        }],
        licence: Licence {
            spdx: MIT,
            url: "https://github.com/jantic/DeOldify/blob/master/LICENSE",
        },
        source: "https://huggingface.co/facefusion/models-3.0.0",
    },
    ModelSpec {
        id: "depth-anything-v2-small",
        name: "Depth Anything V2 (small)",
        purpose: "Works out how far away each pixel is, for portrait blur.",
        task: Task::Depth,
        step: "7f",
        default_for_task: true,
        files: &[ModelFile {
            name: "model.onnx",
            url: "https://huggingface.co/onnx-community/depth-anything-v2-small/resolve/4472b7362082ad9968fee890ca0f1e5aca36b93d/onnx/model.onnx",
            size: 99_060_839,
            sha256: "afb6a5c28f3b6bf1618c6e43f02073ef9dfdc70e937502d51603e57b0a1df10c",
        }],
        licence: Licence {
            spdx: APACHE,
            url: "https://huggingface.co/depth-anything/Depth-Anything-V2-Small",
        },
        source: "https://huggingface.co/onnx-community/depth-anything-v2-small",
    },
    ModelSpec {
        id: "ppocr-v5-detect",
        name: "PP-OCRv5 text finder",
        purpose: "Finds lines of text in an image, before they are read.",
        task: Task::FindText,
        step: "7f",
        default_for_task: true,
        files: &[ModelFile {
            name: "det.onnx",
            url: "https://huggingface.co/monkt/paddleocr-onnx/resolve/7b02d0a30a07ba2b92ad1ff5a8941ae2c633de65/detection/v5/det.onnx",
            size: 88_030_804,
            sha256: "61824840edf6e74581898930b8091b1b2318f4b2705a2e8a40ad3de7ac480133",
        }],
        licence: Licence {
            spdx: APACHE,
            url: "https://github.com/PaddlePaddle/PaddleOCR/blob/main/LICENSE",
        },
        source: "https://huggingface.co/monkt/paddleocr-onnx",
    },
    ModelSpec {
        id: "ppocr-v5-english",
        name: "PP-OCRv5 English reader",
        purpose: "Reads English text found in an image.",
        task: Task::ReadText,
        step: "7f",
        default_for_task: true,
        files: &[
            ModelFile {
                name: "rec.onnx",
                url: "https://huggingface.co/monkt/paddleocr-onnx/resolve/7b02d0a30a07ba2b92ad1ff5a8941ae2c633de65/languages/english/rec.onnx",
                size: 7_830_888,
                sha256: "4e16deb22c4da6468bdca539b2cd3c8687825538b67109177c47d359ab994cd7",
            },
            ModelFile {
                name: "dict.txt",
                url: "https://huggingface.co/monkt/paddleocr-onnx/resolve/7b02d0a30a07ba2b92ad1ff5a8941ae2c633de65/languages/english/dict.txt",
                size: 1_416,
                sha256: "e025a66d31f327ba0c232e03f407ae8d105e1e709e7ccb3f408aa778c24e70d6",
            },
        ],
        licence: Licence {
            spdx: APACHE,
            url: "https://github.com/PaddlePaddle/PaddleOCR/blob/main/LICENSE",
        },
        source: "https://huggingface.co/monkt/paddleocr-onnx",
    },
    ModelSpec {
        id: "ppocr-v5-latin",
        name: "PP-OCRv5 Latin reader",
        purpose: "Reads French, German, Spanish, Italian, Portuguese and 27 more languages.",
        task: Task::ReadText,
        step: "7f",
        default_for_task: false,
        files: &[
            ModelFile {
                name: "rec.onnx",
                url: "https://huggingface.co/monkt/paddleocr-onnx/resolve/7b02d0a30a07ba2b92ad1ff5a8941ae2c633de65/languages/latin/rec.onnx",
                size: 7_862_832,
                sha256: "614ffc2d6d3902d360fad7f1b0dd455ee45e877069d14c4e51a99dc4ef144409",
            },
            ModelFile {
                name: "dict.txt",
                url: "https://huggingface.co/monkt/paddleocr-onnx/resolve/7b02d0a30a07ba2b92ad1ff5a8941ae2c633de65/languages/latin/dict.txt",
                size: 1_634,
                sha256: "3c0a8a79b612653c25f765271714f71281e4e955962c153e272b7b8c1d2b13ff",
            },
        ],
        licence: Licence {
            spdx: APACHE,
            url: "https://github.com/PaddlePaddle/PaddleOCR/blob/main/LICENSE",
        },
        source: "https://huggingface.co/monkt/paddleocr-onnx",
    },
];

/// a model by id
pub fn find(id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.id == id)
}

/// the model a tool uses for a task when it does not ask for one by name
pub fn default_for(task: Task) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|m| m.task == task && m.default_for_task)
}

/// checks one spec, for the tests and for models added later by plugins
pub fn problems(spec: &ModelSpec) -> Vec<String> {
    let mut out = Vec::new();
    let id_ok = !spec.id.is_empty()
        && spec
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
    if !id_ok {
        out.push(format!(
            "{}: the id must be lowercase letters, digits, - and .",
            spec.id
        ));
    }
    if spec.files.is_empty() {
        out.push(format!("{}: no files", spec.id));
    }
    if !SHIPPABLE_LICENCES.contains(&spec.licence.spdx) {
        out.push(format!("{}: {} cannot ship", spec.id, spec.licence.spdx));
    }
    for (i, file) in spec.files.iter().enumerate() {
        if !file.url.starts_with("https://") {
            out.push(format!("{}: {} is not https", spec.id, file.name));
        }
        if file.url.contains("/resolve/main/") {
            out.push(format!("{}: {} must pin a commit", spec.id, file.name));
        }
        if file.size == 0 {
            out.push(format!("{}: {} has no size", spec.id, file.name));
        }
        if !crate::checksum::is_sha256_hex(file.sha256) {
            out.push(format!("{}: {} has a bad sha256", spec.id, file.name));
        }
        let safe = !file.name.is_empty()
            && !file.name.contains(['/', '\\'])
            && !file.name.starts_with('.');
        if !safe {
            out.push(format!(
                "{}: {} is not a plain file name",
                spec.id, file.name
            ));
        }
        if spec.files[..i].iter().any(|f| f.name == file.name) {
            out.push(format!("{}: {} is listed twice", spec.id, file.name));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_model_is_well_formed_and_can_ship() {
        let found: Vec<String> = MODELS.iter().flat_map(problems).collect();
        assert!(found.is_empty(), "{found:#?}");
    }

    #[test]
    fn ids_are_unique() {
        let mut seen = HashSet::new();
        for m in MODELS {
            assert!(seen.insert(m.id), "{} twice", m.id);
        }
    }

    #[test]
    fn every_task_has_exactly_one_default() {
        let tasks: HashSet<Task> = MODELS.iter().map(|m| m.task).collect();
        for task in tasks {
            let defaults = MODELS
                .iter()
                .filter(|m| m.task == task && m.default_for_task)
                .count();
            assert_eq!(defaults, 1, "{task:?}");
            assert_eq!(default_for(task).map(|m| m.task), Some(task));
        }
    }

    #[test]
    fn the_models_later_steps_need_are_all_here() {
        for task in [
            Task::RemoveBackground,
            Task::ClickSelect,
            Task::RemoveObject,
            Task::Upscale,
            Task::RestoreFace,
            Task::FindFaces,
            Task::FaceLandmarks,
            Task::Colourise,
            Task::Depth,
            Task::FindText,
            Task::ReadText,
        ] {
            assert!(default_for(task).is_some(), "{task:?}");
        }
    }

    #[test]
    fn finds_by_id_and_adds_up_sizes() {
        let sam = find("sam2.1-tiny").expect("sam is registered");
        assert_eq!(sam.files.len(), 4);
        assert_eq!(sam.main_file().name, "vision_encoder.onnx");
        assert_eq!(sam.size(), 354_238 + 134_084_864 + 213_114 + 20_958_208);
        assert!(find("codeformer").is_none());
    }

    #[test]
    fn problems_catches_bad_entries() {
        let bad = ModelSpec {
            id: "Bad Id",
            licence: Licence {
                spdx: "CC-BY-NC-4.0",
                url: "",
            },
            files: &[
                ModelFile {
                    name: "../x.onnx",
                    url: "http://example.com/resolve/main/x.onnx",
                    size: 0,
                    sha256: "abc",
                },
                ModelFile {
                    name: "../x.onnx",
                    url: "https://example.com/x",
                    size: 1,
                    sha256: "abc",
                },
            ],
            ..MODELS[0]
        };
        let found = problems(&bad);
        for words in [
            "id",
            "cannot ship",
            "not https",
            "pin a commit",
            "no size",
            "sha256",
            "plain file",
            "twice",
        ] {
            assert!(
                found.iter().any(|p| p.contains(words)),
                "{words}: {found:?}"
            );
        }
    }
}
