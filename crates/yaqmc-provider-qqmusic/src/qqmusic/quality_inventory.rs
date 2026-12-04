use serde::Deserialize;
use yaqmc_provider_api::{AudioCodec, AudioFormatInfo, AudioQuality};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct CatalogFileSizes {
    #[serde(alias = "size128")]
    size_128mp3: Option<i64>,
    size_96aac: Option<i64>,
    #[serde(alias = "size320")]
    size_320mp3: Option<i64>,
    size_192aac: Option<i64>,
    #[serde(alias = "sizeflac")]
    size_flac: Option<i64>,
    size_hires: Option<i64>,
    size_new: Vec<i64>,
    hires_sample: u32,
    hires_bitdepth: u16,
}

impl From<&qqmusic_api::File> for CatalogFileSizes {
    fn from(file: &qqmusic_api::File) -> Self {
        let reported = |size| (size > 0).then_some(size);
        Self {
            size_128mp3: reported(file.size_128mp3),
            size_96aac: reported(file.size_96aac),
            size_320mp3: reported(file.size_320mp3),
            size_192aac: reported(file.size_192aac),
            size_flac: reported(file.size_flac),
            size_new: file.size_new.clone(),
            ..Self::default()
        }
    }
}

impl CatalogFileSizes {
    pub(super) fn formats(&self) -> Vec<AudioFormatInfo> {
        use AudioCodec::{Aac, Flac, Mp3};
        use AudioQuality::{HiRes, High, Lossless, Master, Standard};
        [
            (self.size_new.first().copied(), Master, Flac, None),
            (self.size_128mp3, Standard, Mp3, Some(128)),
            (self.size_96aac, Standard, Aac, Some(96)),
            (self.size_192aac, High, Aac, Some(192)),
            (self.size_320mp3, High, Mp3, Some(320)),
            (self.size_flac, Lossless, Flac, None),
            (self.size_hires, HiRes, Flac, None),
        ]
        .into_iter()
        .filter(|(size, ..)| size.is_some_and(|bytes| bytes > 0))
        .map(|(_, quality, codec, bitrate_kbps)| AudioFormatInfo {
            quality,
            codec,
            bitrate_kbps,
            sample_rate_hz: (quality == HiRes && self.hires_sample > 0)
                .then_some(self.hires_sample),
            bit_depth: (quality == HiRes && self.hires_bitdepth > 0).then_some(self.hires_bitdepth),
            lossless: codec == Flac,
        })
        .collect()
    }

    pub(super) fn unavailable(&self) -> Vec<AudioQuality> {
        use AudioQuality::{HiRes, High, Lossless, Master, Standard};
        [
            (
                Standard,
                self.size_128mp3 == Some(0) && self.size_96aac == Some(0),
            ),
            (
                High,
                self.size_320mp3 == Some(0) && self.size_192aac == Some(0),
            ),
            (Lossless, self.size_flac == Some(0)),
            (HiRes, self.size_hires == Some(0)),
            (Master, self.size_new.first() == Some(&0)),
        ]
        .into_iter()
        .filter_map(|(quality, missing)| missing.then_some(quality))
        .collect()
    }
}
