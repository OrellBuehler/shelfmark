use std::fs::{self, File};
use std::io;
use std::path::Path;

use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::{Error, Result};

pub(crate) const LAYOUT: &str = "pp-doclayoutv4.onnx";
pub(crate) const DETECTION: &str = "pp-ocrv6-small-det.onnx";
pub(crate) const RECOGNITION: &str = "pp-ocrv6-small-rec.onnx";
pub(crate) const CHARACTERS: &str = "pp-ocrv6-characters.txt";

pub struct Download {
    pub name: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub unpack: Option<(&'static str, u64)>,
}

macro_rules! runtime {
    ($name:literal, $path:literal, $size:literal, $sha256:literal, $member:literal, $unpacked:literal) => {
        Some(Download {
            name: $name,
            url: concat!("https://files.pythonhosted.org/packages/", $path),
            size: $size,
            sha256: $sha256,
            unpack: Some((concat!("onnxruntime/capi/", $member), $unpacked)),
        })
    };
}

#[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "x86_64"))]
const RUNTIME: Option<Download> = runtime!(
    "libonnxruntime-1.23.2.so",
    "ef/88/9cc25d2bafe6bc0d4d3c1db3ade98196d5b355c0b273e6a5dc09c5d5d0d5/onnxruntime-1.23.2-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
    17_382_649,
    "0f9b4ae77f8e3c9bee50c27bc1beede83f786fe1d52e99ac85aa8d65a01e9b77",
    "libonnxruntime.so.1.23.2",
    22_326_072
);

#[cfg(all(target_os = "linux", target_env = "gnu", target_arch = "aarch64"))]
const RUNTIME: Option<Download> = runtime!(
    "libonnxruntime-1.23.2.so",
    "3c/35/4e40f2fba272a6698d62be2cd21ddc3675edfc1a4b9ddefcc4648f115315/onnxruntime-1.23.2-cp312-cp312-manylinux_2_27_aarch64.manylinux_2_28_aarch64.whl",
    15_226_915,
    "76ff670550dc23e58ea9bc53b5149b99a44e63b34b524f7b8547469aaa0dcb8c",
    "libonnxruntime.so.1.23.2",
    18_693_384
);

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const RUNTIME: Option<Download> = runtime!(
    "libonnxruntime-1.23.2.dylib",
    "1b/9e/f748cd64161213adeef83d0cb16cb8ace1e62fa501033acdd9f9341fff57/onnxruntime-1.23.2-cp312-cp312-macosx_13_0_arm64.whl",
    17_195_929,
    "b8f029a6b98d3cf5be564d52802bb50a8489ab73409fa9db0bf583eabb7c2321",
    "libonnxruntime.1.23.2.dylib",
    27_623_992
);

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const RUNTIME: Option<Download> = runtime!(
    "libonnxruntime-1.23.2.dylib",
    "91/9d/a81aafd899b900101988ead7fb14974c8a58695338ab6a0f3d6b0100f30b/onnxruntime-1.23.2-cp312-cp312-macosx_13_0_x86_64.whl",
    19_157_705,
    "218295a8acae83905f6f1aed8cacb8e3eb3bd7513a13fe4ba3b2664a19fc4a6b",
    "libonnxruntime.1.23.2.dylib",
    30_819_512
);

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
const RUNTIME: Option<Download> = runtime!(
    "onnxruntime-1.23.2.dll",
    "c0/b4/569d298f9fc4d286c11c45e85d9ffa9e877af12ace98af8cab52396e8f46/onnxruntime-1.23.2-cp312-cp312-win_amd64.whl",
    13_470_528,
    "25de5214923ce941a3523739d34a520aac30f21e631de53bba9174dc9c004435",
    "onnxruntime.dll",
    15_709_728
);

#[cfg(not(any(
    all(
        target_os = "linux",
        target_env = "gnu",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(
        target_os = "macos",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    all(target_os = "windows", target_arch = "x86_64")
)))]
const RUNTIME: Option<Download> = None;

const MODELS: [Download; 4] = [
    Download {
        name: LAYOUT,
        url: "https://huggingface.co/PaddlePaddle/PP-DocLayoutV4_onnx/resolve/beb3488e0d7f3a3610d5dc9c2277de8fbdf40d1c/inference.onnx",
        size: 136_832_715,
        sha256: "47e158c877ba082674a00463e01a52aa84917f3ba5a2c77731688c85eb4b6e75",
        unpack: None,
    },
    Download {
        name: DETECTION,
        url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det_onnx/resolve/28fe5895c24fd108c19eb3e8479f4ab385fbfc62/inference.onnx",
        size: 9_880_512,
        sha256: "d73e0058b7a8086bbd57f3d10b8bcd4ff95363f67e06e2762b5e814fe9c9410e",
        unpack: None,
    },
    Download {
        name: RECOGNITION,
        url: "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec_onnx/resolve/b8f84f0b80c529de40b4fbb3544b84fa7233a513/inference.onnx",
        size: 21_159_378,
        sha256: "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
        unpack: None,
    },
    Download {
        name: CHARACTERS,
        url: "https://raw.githubusercontent.com/PaddlePaddle/PaddleOCR/v3.8.0/ppocr/utils/dict/ppocrv6_dict.txt",
        size: 74_947,
        sha256: "b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d",
        unpack: None,
    },
];

static FILES: ([Download; 4], Option<Download>) = (MODELS, RUNTIME);

fn all() -> impl Iterator<Item = &'static Download> {
    FILES.0.iter().chain(&FILES.1)
}

pub fn runtime() -> Option<&'static Download> {
    FILES.1.as_ref()
}

pub fn supported() -> bool {
    FILES.1.is_some()
}

pub fn absent(dir: &Path, file: &Download) -> bool {
    let size = file.unpack.map_or(file.size, |(_, size)| size);
    fs::metadata(dir.join(file.name)).map_or(true, |found| found.len() != size)
}

pub fn missing(dir: &Path) -> Vec<&'static Download> {
    all().filter(|file| absent(dir, file)).collect()
}

pub fn install(dir: &Path, file: &Download, downloaded: &Path) -> Result<()> {
    let hash = Sha256::digest(fs::read(downloaded)?);
    let hash: String = hash.iter().map(|b| format!("{b:02x}")).collect();
    if hash != file.sha256 {
        fs::remove_file(downloaded)?;
        return Err(Error::Checksum(file.name));
    }
    let target = dir.join(file.name);
    let Some((member, _)) = file.unpack else {
        return Ok(fs::rename(downloaded, target)?);
    };
    let unpacked = dir.join(format!("{}.unpacked", file.name));
    let mut archive = ZipArchive::new(File::open(downloaded)?)?;
    io::copy(&mut archive.by_name(member)?, &mut File::create(&unpacked)?)?;
    fs::rename(unpacked, target)?;
    Ok(fs::remove_file(downloaded)?)
}

pub fn sweep(dir: &Path) {
    keep_only(dir, &all().collect::<Vec<_>>());
}

pub fn keep_only(dir: &Path, files: &[&Download]) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if !files.iter().any(|file| name.to_string_lossy().starts_with(file.name)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}
