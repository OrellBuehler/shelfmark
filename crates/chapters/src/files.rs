use shelfmark_reflow::Download;

pub(crate) const ENCODER: &str = "whisper-base-encoder.onnx";
pub(crate) const DECODER: &str = "whisper-base-decoder.onnx";
pub(crate) const WORDS: &str = "whisper-base-words.json";

pub static MODELS: [Download; 3] = [
    Download {
        name: ENCODER,
        url: "https://huggingface.co/onnx-community/whisper-base/resolve/27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c/onnx/encoder_model_quantized.onnx",
        size: 23_201_314,
        sha256: "5862993336bf33acd23736071aae2b32261d3b1b2f37780194460d4ef974dd46",
        unpack: None,
    },
    Download {
        name: DECODER,
        url: "https://huggingface.co/onnx-community/whisper-base/resolve/27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c/onnx/decoder_model_merged_int8.onnx",
        size: 53_693_315,
        sha256: "fa3ef9902734ce5ae6f9ef2bdb2ba9a6c4b5785b09f4f420ce036573dc9d090b",
        unpack: None,
    },
    Download {
        name: WORDS,
        url: "https://huggingface.co/onnx-community/whisper-base/resolve/27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c/vocab.json",
        size: 1_036_584,
        sha256: "50d6a919f0a0601d56a04eb583c780d18553aa388254ba3158eb6a00f13e2c1a",
        unpack: None,
    },
];
