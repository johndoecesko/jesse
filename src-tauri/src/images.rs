//! Подготовка изображений из буфера обмена к отправке модели.

use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::jpeg::JpegEncoder, imageops::FilterType, DynamicImage, ImageFormat};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

pub const MAX_IMAGES: usize = 10;
const MAX_INPUT_BYTES: usize = 40 * 1024 * 1024;
/// Самый строгий лимит у провайдеров — 5 МБ в base64.
const MAX_BYTES: usize = 3_600_000;
/// Этого хватает, чтобы читать текст на снимке экрана. Больше модели обычно уменьшают сами.
const MAX_EDGE: u32 = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Image {
    pub media_type: String,
    /// Содержимое в base64.
    pub data: String,
    pub width: u32,
    pub height: u32,
}

impl Image {
    /// Оценка по правилу Anthropic: один токен на участок 28×28. У других моделей расход иной.
    pub fn tokens(&self) -> u64 {
        u64::from(self.width.div_ceil(28)) * u64::from(self.height.div_ceil(28))
    }
}

/// Проверяет изображение и при необходимости уменьшает его.
pub fn prepare(data: &str) -> Result<Image, String> {
    if data.len() / 4 * 3 > MAX_INPUT_BYTES {
        return Err("Изображение больше 40 МБ.".into());
    }
    let mut bytes = STANDARD
        .decode(data)
        .map_err(|e| format!("Не удалось прочитать изображение: {e}"))?;
    let unsupported = |_| "Поддерживаются изображения PNG, JPEG и WebP.".to_string();
    let mut format = image::guess_format(&bytes).map_err(unsupported)?;
    let mut picture = image::load_from_memory_with_format(&bytes, format)
        .map_err(|e| format!("Не удалось прочитать изображение: {e}"))?;
    if picture.width().max(picture.height()) > MAX_EDGE {
        picture = picture.resize(MAX_EDGE, MAX_EDGE, FilterType::CatmullRom);
        format = ImageFormat::Png;
        bytes = encode_png(&picture)?;
    }
    if bytes.len() > MAX_BYTES {
        format = ImageFormat::Jpeg;
        bytes = encode_jpeg(&picture)?;
    }
    if bytes.len() > MAX_BYTES {
        return Err("Изображение слишком большое даже после сжатия.".into());
    }
    Ok(Image {
        media_type: format.to_mime_type().to_owned(),
        data: STANDARD.encode(&bytes),
        width: picture.width(),
        height: picture.height(),
    })
}

fn encode_png(picture: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    picture
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("Не удалось сжать изображение: {e}"))?;
    Ok(out.into_inner())
}

fn encode_jpeg(picture: &DynamicImage) -> Result<Vec<u8>, String> {
    // В JPEG нет прозрачности: без подложки прозрачные места стали бы чёрными.
    let mut flat = image::RgbaImage::from_pixel(
        picture.width(),
        picture.height(),
        image::Rgba([255, 255, 255, 255]),
    );
    image::imageops::overlay(&mut flat, &picture.to_rgba8(), 0, 0);
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 85)
        .encode_image(&DynamicImage::ImageRgba8(flat).to_rgb8())
        .map_err(|e| format!("Не удалось сжать изображение: {e}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbaImage;

    fn png(picture: RgbaImage) -> String {
        STANDARD.encode(encode_png(&picture.into()).unwrap())
    }

    #[test]
    fn small_images_are_unchanged_and_large_are_reduced() {
        let small = png(RgbaImage::new(100, 57));
        let result = prepare(&small).unwrap();
        assert_eq!(result.data, small);
        assert_eq!(result.media_type, "image/png");
        assert_eq!(result.tokens(), 4 * 3);
        let result = prepare(&png(RgbaImage::new(4000, 1000))).unwrap();
        assert_eq!((result.width, result.height), (2000, 500));
    }

    #[test]
    fn noisy_images_fit_the_limit_on_a_white_background() {
        let mut seed = 1u32;
        let noise = RgbaImage::from_fn(1200, 1200, |x, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [r, g, b, _] = seed.to_be_bytes();
            image::Rgba([r, g, b, if x < 600 { 0 } else { 255 }])
        });
        let result = prepare(&png(noise)).unwrap();
        assert_eq!(result.media_type, "image/jpeg");
        let bytes = STANDARD.decode(&result.data).unwrap();
        assert!(bytes.len() <= MAX_BYTES);
        let pixel = image::load_from_memory(&bytes).unwrap().to_rgb8();
        assert!(pixel.get_pixel(100, 100).0.iter().all(|c| *c > 245));
    }

    #[test]
    fn rejects_other_data() {
        assert!(prepare("не base64").is_err());
        assert!(prepare(&STANDARD.encode("текст")).is_err());
        let whole = STANDARD.decode(png(RgbaImage::new(50, 50))).unwrap();
        assert!(prepare(&STANDARD.encode(&whole[..40])).is_err());
    }
}
