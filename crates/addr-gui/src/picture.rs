//! Images de profil des Loadouts : décodage (PNG, JPEG, BMP, WebP), recadrage carré centré et réduction
//! à [`SIZE`] px, réencodage en PNG avant l'écriture par `Store::set_image`.

use std::io::Cursor;

use image_webp::WebPDecoder;
use zune_bmp::BmpDecoder;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// Côté de l'image enregistrée (la plus grande taille affichée, D72).
pub const SIZE: u32 = 128;
/// Côté maximal d'une image choisie (garde-fou mémoire).
const MAX_SIDE: u32 = 8192;
/// Taille maximale du fichier choisi.
pub const MAX_FILE: u64 = 32 * 1024 * 1024;

/// Image décodée, pixels RGBA 8 bits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    /// Largeur en pixels.
    pub width: u32,
    /// Hauteur en pixels.
    pub height: u32,
    /// `width × height × 4` octets.
    pub rgba: Vec<u8>,
}

/// Image illisible ; le détail est technique (la phrase est rédigée dans Slint).
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct PictureError(String);

fn bad(e: impl std::fmt::Display) -> PictureError {
    PictureError(e.to_string())
}

/// Décode un PNG, un JPEG, un BMP ou un WebP (reconnu à son contenu, pas à l'extension).
pub fn decode(data: &[u8]) -> Result<Pixels, PictureError> {
    let pixels = if data.starts_with(b"\x89PNG") {
        decode_png(data)?
    } else if data.starts_with(&[0xff, 0xd8]) {
        decode_jpeg(data)?
    } else if data.starts_with(b"BM") {
        decode_bmp(data)?
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP") {
        decode_webp(data)?
    } else {
        return Err(bad("format non reconnu (PNG, JPEG, BMP ou WebP attendu)"));
    };
    let expected = u64::from(pixels.width) * u64::from(pixels.height) * 4;
    if pixels.width == 0 || pixels.height == 0 || pixels.rgba.len() as u64 != expected {
        return Err(bad("dimensions invalides"));
    }
    Ok(pixels)
}

fn decode_png(data: &[u8]) -> Result<Pixels, PictureError> {
    let mut decoder = png::Decoder::new(Cursor::new(data));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().map_err(bad)?;
    let info = reader.info();
    if info.width > MAX_SIDE || info.height > MAX_SIDE {
        return Err(bad("image trop grande"));
    }
    let size = reader
        .output_buffer_size()
        .ok_or_else(|| bad("image trop grande"))?;
    let mut buf = vec![0; size];
    let frame = reader.next_frame(&mut buf).map_err(bad)?;
    let data = buf.get(..frame.buffer_size()).unwrap_or_default();
    let rgba = match frame.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| [v, v, v, a])
            .collect(),
        other => return Err(bad(format!("couleurs {other:?}"))),
    };
    Ok(Pixels {
        width: frame.width,
        height: frame.height,
        rgba,
    })
}

fn decode_jpeg(data: &[u8]) -> Result<Pixels, PictureError> {
    let side = MAX_SIDE as usize;
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(side)
        .set_max_height(side);
    let mut decoder = JpegDecoder::new_with_options(Cursor::new(data), options);
    decoder.decode_headers().map_err(bad)?;
    let size = decoder
        .output_buffer_size()
        .ok_or_else(|| bad("en-têtes JPEG invalides"))?;
    let mut rgba = vec![0; size];
    decoder.decode_into(&mut rgba).map_err(bad)?;
    let info = decoder
        .info()
        .ok_or_else(|| bad("en-têtes JPEG invalides"))?;
    Ok(Pixels {
        width: u32::from(info.width),
        height: u32::from(info.height),
        rgba,
    })
}

/// Erreur de zune-bmp (qui n'implémente que `Debug`).
fn bad_bmp(e: zune_bmp::BmpDecoderErrors) -> PictureError {
    PictureError(format!("{e:?}"))
}

fn decode_bmp(data: &[u8]) -> Result<Pixels, PictureError> {
    let side = MAX_SIDE as usize;
    let options = DecoderOptions::default()
        .set_max_width(side)
        .set_max_height(side);
    let mut decoder = BmpDecoder::new_with_options(Cursor::new(data), options);
    decoder.decode_headers().map_err(bad_bmp)?;
    let (width, height) = decoder
        .dimensions()
        .ok_or_else(|| bad("en-têtes BMP invalides"))?;
    let components = decoder
        .colorspace()
        .ok_or_else(|| bad("en-têtes BMP invalides"))?
        .num_components();
    let raw = decoder.decode().map_err(bad_bmp)?;
    Ok(Pixels {
        width: u32::try_from(width).map_err(bad)?,
        height: u32::try_from(height).map_err(bad)?,
        rgba: to_rgba(&raw, components)?,
    })
}

fn decode_webp(data: &[u8]) -> Result<Pixels, PictureError> {
    let mut decoder = WebPDecoder::new(Cursor::new(data)).map_err(bad)?;
    let (width, height) = decoder.dimensions();
    if width > MAX_SIDE || height > MAX_SIDE {
        return Err(bad("image trop grande"));
    }
    let size = decoder
        .output_buffer_size()
        .ok_or_else(|| bad("image trop grande"))?;
    let mut raw = vec![0; size];
    // Image animée : la première image seulement.
    decoder.read_image(&mut raw).map_err(bad)?;
    let components = if decoder.has_alpha() { 4 } else { 3 };
    Ok(Pixels {
        width,
        height,
        rgba: to_rgba(&raw, components)?,
    })
}

/// Pixels gris, RVB ou RVBA 8 bits → RVBA.
fn to_rgba(raw: &[u8], components: usize) -> Result<Vec<u8>, PictureError> {
    Ok(match components {
        4 => raw.to_vec(),
        3 => raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        2 => raw
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[v, a]| [v, v, v, a])
            .collect(),
        1 => raw.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        n => return Err(bad(format!("{n} composantes par pixel"))),
    })
}

/// Carré centré réduit à `SIZE` px au plus (moyenne des pixels couverts, pas d'agrandissement).
pub fn thumbnail(src: &Pixels) -> Pixels {
    let crop = src.width.min(src.height);
    let (x0, y0) = ((src.width - crop) / 2, (src.height - crop) / 2);
    let side = crop.min(SIZE);
    let mut rgba = Vec::with_capacity((side * side * 4) as usize);
    // Pixels source [start, end) couverts par le pixel `i` de la sortie.
    let span = |i: u32| {
        let start = u64::from(i) * u64::from(crop) / u64::from(side);
        let end = (u64::from(i + 1) * u64::from(crop) / u64::from(side)).max(start + 1);
        (start as u32, end as u32)
    };
    for oy in 0..side {
        let (ys, ye) = span(oy);
        for ox in 0..side {
            let (xs, xe) = span(ox);
            let mut sum = [0u64; 4];
            for y in ys..ye {
                let row = ((y0 + y) * src.width) as usize;
                for x in xs..xe {
                    let p = (row + (x0 + x) as usize) * 4;
                    if let Some(px) = src.rgba.get(p..p + 4) {
                        // Couleurs pondérées par l'alpha : pas de liseré sombre sur les bords.
                        let a = u64::from(px[3]);
                        sum[0] += u64::from(px[0]) * a;
                        sum[1] += u64::from(px[1]) * a;
                        sum[2] += u64::from(px[2]) * a;
                        sum[3] += a;
                    }
                }
            }
            let n = u64::from(ye - ys) * u64::from(xe - xs);
            let channel = |c: u64| c.checked_div(sum[3]).unwrap_or(0) as u8;
            rgba.extend_from_slice(&[
                channel(sum[0]),
                channel(sum[1]),
                channel(sum[2]),
                (sum[3] / n) as u8,
            ]);
        }
    }
    Pixels {
        width: side,
        height: side,
        rgba,
    }
}

/// Encode en PNG RGBA.
pub fn encode_png(p: &Pixels) -> Result<Vec<u8>, PictureError> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, p.width, p.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(bad)?;
    writer.write_image_data(&p.rgba).map_err(bad)?;
    writer.finish().map_err(bad)?;
    Ok(out)
}

/// Fichier choisi → PNG carré de `SIZE` px au plus, prêt pour `Store::set_image`.
pub fn prepare(data: &[u8]) -> Result<Vec<u8>, PictureError> {
    encode_png(&thumbnail(&decode(data)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, px: [u8; 4]) -> Pixels {
        Pixels {
            width,
            height,
            rgba: px.repeat((width * height) as usize),
        }
    }

    #[test]
    fn large_picture_becomes_a_centered_square() {
        // Bande gauche rouge, centre vert, bande droite bleue : seul le centre reste.
        let mut p = solid(400, 200, [0, 255, 0, 255]);
        for y in 0..200 {
            for x in (0..100).chain(300..400) {
                let i = ((y * 400 + x) * 4) as usize;
                p.rgba[i..i + 4].copy_from_slice(&[255, 0, 0, 255]);
            }
        }
        let t = thumbnail(&p);
        assert_eq!((t.width, t.height), (SIZE, SIZE));
        assert!(t.rgba.chunks(4).all(|c| c == [0, 255, 0, 255]));
    }

    #[test]
    fn small_picture_is_not_enlarged() {
        let t = thumbnail(&solid(40, 60, [1, 2, 3, 128]));
        assert_eq!((t.width, t.height), (40, 40));
        assert_eq!(&t.rgba[..4], &[1, 2, 3, 128]);
    }

    #[test]
    fn png_round_trip() {
        let p = solid(300, 300, [10, 20, 30, 255]);
        let png = prepare(&encode_png(&p).unwrap()).unwrap();
        assert!(addr_core::image::is_valid(&png));
        let back = decode(&png).unwrap();
        assert_eq!((back.width, back.height), (SIZE, SIZE));
        assert_eq!(&back.rgba[..4], &[10, 20, 30, 255]);
    }

    /// BMP non compressé, lignes de bas en haut complétées à 4 octets ; `px` en BVR(A).
    fn bmp(width: u32, height: u32, bits: u16, px: &[u8]) -> Vec<u8> {
        let bpp = u32::from(bits / 8);
        let row = (width * bpp).div_ceil(4) * 4;
        let size = 54 + row * height;
        let mut out = b"BM".to_vec();
        for v in [size, 0, 54, 40, width, height] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        for v in [0u32, row * height, 2835, 2835, 0, 0] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for _ in 0..height {
            for _ in 0..width {
                out.extend_from_slice(px);
            }
            out.resize(out.len() + (row - width * bpp) as usize, 0);
        }
        out
    }

    #[test]
    fn bmp_24_bits_is_decoded() {
        let p = decode(&bmp(3, 2, 24, &[30, 20, 10])).unwrap();
        assert_eq!((p.width, p.height), (3, 2));
        assert!(p.rgba.chunks(4).all(|c| c == [10, 20, 30, 255]));
        assert!(addr_core::image::is_valid(
            &prepare(&bmp(300, 200, 24, &[0; 3])).unwrap()
        ));
    }

    #[test]
    fn bmp_32_bits_is_decoded() {
        let p = decode(&bmp(2, 2, 32, &[30, 20, 10, 255])).unwrap();
        assert_eq!((p.width, p.height), (2, 2));
        assert_eq!(&p.rgba[..3], &[10, 20, 30]);
    }

    fn webp(p: &Pixels) -> Vec<u8> {
        let mut out = Vec::new();
        image_webp::WebPEncoder::new(&mut out)
            .encode(&p.rgba, p.width, p.height, image_webp::ColorType::Rgba8)
            .unwrap();
        out
    }

    #[test]
    fn webp_is_decoded_with_alpha() {
        let src = solid(200, 100, [10, 20, 30, 128]);
        let p = decode(&webp(&src)).unwrap();
        assert_eq!(p, src);
        let png = prepare(&webp(&src)).unwrap();
        assert!(addr_core::image::is_valid(&png));
        assert_eq!(decode(&png).unwrap().width, 100);
    }

    #[test]
    fn webp_without_alpha_is_decoded() {
        let mut out = Vec::new();
        image_webp::WebPEncoder::new(&mut out)
            .encode(&[10, 20, 30].repeat(4), 2, 2, image_webp::ColorType::Rgb8)
            .unwrap();
        let p = decode(&out).unwrap();
        assert_eq!(p.rgba, [10, 20, 30, 255].repeat(4));
    }

    #[test]
    fn unknown_format_is_refused() {
        assert!(prepare(b"GIF89a....").is_err());
        assert!(prepare(&[0xff, 0xd8, 0, 0]).is_err());
        assert!(prepare(b"BM\0\0").is_err());
        assert!(prepare(b"RIFF\0\0\0\0WEBPVP8 ").is_err());
    }
}
