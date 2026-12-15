//! Lecture minimale d'une archive zip (archives `.addr`, exports `.ckb` de ckb-next) : fichiers stockés ou
//! compressés en deflate, sans chiffrement. Tailles bornées pour ne pas exploser en mémoire.

use std::io::Read;

/// Taille maximale d'un fichier décompressé.
const MAX_ENTRY: usize = 16 * 1024 * 1024;
/// Nombre maximal de fichiers lus (un Loadout et son image = 2 fichiers).
const MAX_ENTRIES: usize = 1024;
/// Taille maximale de l'ensemble des fichiers décompressés.
const MAX_TOTAL: usize = 64 * 1024 * 1024;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const END_SIG: u32 = 0x0605_4b50;

/// Fichiers (nom, contenu) de l'archive, dans l'ordre du répertoire central (fin de
/// l'archive, qui porte les tailles fiables). Erreur : texte lisible.
pub fn entries(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    // Fin du répertoire central : 22 octets + commentaire (≤ 64 Kio), cherchée depuis la fin.
    let end = (0..data.len().saturating_sub(21))
        .rev()
        .take(22 + 0xffff)
        .find(|&p| u32_at(data, p) == Some(END_SIG))
        .ok_or("archive zip vide ou invalide")?;
    let count = num(data, end + 10, 2)?;
    let mut pos = num(data, end + 16, 4)?;
    if count > MAX_ENTRIES {
        return Err("archive : trop de fichiers".into());
    }
    let mut out = Vec::with_capacity(count);
    let mut total = 0usize;
    for _ in 0..count {
        if u32_at(data, pos) != Some(CENTRAL_SIG) {
            return Err("archive : répertoire central invalide".into());
        }
        let flags = num(data, pos + 8, 2)?;
        let method = num(data, pos + 10, 2)?;
        let packed = num(data, pos + 20, 4)?;
        let name_len = num(data, pos + 28, 2)?;
        let skip = name_len + num(data, pos + 30, 2)? + num(data, pos + 32, 2)?;
        let local = num(data, pos + 42, 4)?;
        let name = bytes(data, pos + 46, name_len)?;
        if flags & 0x1 != 0 {
            return Err("archive chiffrée".into());
        }
        if u32_at(data, local) != Some(LOCAL_SIG) {
            return Err("archive : en-tête de fichier invalide".into());
        }
        let start = local + 30 + num(data, local + 26, 2)? + num(data, local + 28, 2)?;
        let raw = bytes(data, start, packed)?;
        let content = match method {
            0 => raw.to_vec(),
            8 => inflate(raw)?,
            m => return Err(format!("archive : compression {m} non prise en charge")),
        };
        if content.len() > MAX_ENTRY {
            return Err("archive : fichier trop gros".into());
        }
        total += content.len();
        if total > MAX_TOTAL {
            return Err("archive : contenu trop gros".into());
        }
        out.push((String::from_utf8_lossy(name).into_owned(), content));
        pos += 46 + skip;
    }
    Ok(out)
}

/// Entier little-endian de `len` octets à `pos`.
fn num(data: &[u8], pos: usize, len: usize) -> Result<usize, String> {
    let value = bytes(data, pos, len)?
        .iter()
        .rev()
        .fold(0u64, |acc, &b| (acc << 8) | u64::from(b));
    usize::try_from(value).map_err(|_| "archive invalide".to_owned())
}

fn bytes(data: &[u8], pos: usize, len: usize) -> Result<&[u8], String> {
    pos.checked_add(len)
        .and_then(|end| data.get(pos..end))
        .ok_or_else(|| "archive tronquée".to_owned())
}

fn inflate(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(raw)
        .take(MAX_ENTRY as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| format!("archive : décompression impossible ({e})"))?;
    Ok(out)
}

fn u32_at(data: &[u8], pos: usize) -> Option<u32> {
    let b = data.get(pos..pos + 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Fichier prêt à écrire dans l'archive.
struct Packed<'a> {
    name: &'a str,
    /// Contenu tel qu'écrit (compressé ou non).
    data: Vec<u8>,
    /// 0 = stocké, 8 = deflate.
    method: u16,
    crc: u32,
    size: usize,
}

/// Archive zip de fichiers stockés sans compression (les PNG le sont déjà). Tailles bornées
/// par l'appelant (bien en dessous de 4 Gio).
pub fn write(files: &[(&str, &[u8])]) -> Vec<u8> {
    let packed: Vec<Packed<'_>> = files
        .iter()
        .map(|&(name, content)| {
            let mut crc = flate2::Crc::new();
            crc.update(content);
            Packed {
                name,
                data: content.to_vec(),
                method: 0,
                crc: crc.sum(),
                size: content.len(),
            }
        })
        .collect();
    assemble(&packed)
}

/// Entier little-endian sur 4 octets (tailles bornées par l'appelant).
fn le32(n: usize) -> [u8; 4] {
    u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes()
}

/// Entier little-endian sur 2 octets.
fn le16(n: usize) -> [u8; 2] {
    u16::try_from(n).unwrap_or(u16::MAX).to_le_bytes()
}

fn assemble(files: &[Packed<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for f in files {
        // Champs communs : méthode, heure, date, crc, tailles, nom, extra.
        let mut common = Vec::new();
        common.extend_from_slice(&f.method.to_le_bytes());
        common.extend_from_slice(&[0, 0, 0x21, 0]); // 00:00, 1980-01-01
        common.extend_from_slice(&f.crc.to_le_bytes());
        common.extend_from_slice(&le32(f.data.len()));
        common.extend_from_slice(&le32(f.size));
        common.extend_from_slice(&le16(f.name.len()));
        common.extend_from_slice(&[0, 0]);
        central.extend_from_slice(&CENTRAL_SIG.to_le_bytes());
        central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
        central.extend_from_slice(&common);
        central.extend_from_slice(&[0; 6]); // commentaire, disque, attributs internes
        central.extend_from_slice(&[0; 4]); // attributs externes
        central.extend_from_slice(&le32(out.len()));
        central.extend_from_slice(f.name.as_bytes());
        out.extend_from_slice(&LOCAL_SIG.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0]);
        out.extend_from_slice(&common);
        out.extend_from_slice(f.name.as_bytes());
        out.extend_from_slice(&f.data);
    }
    let offset = out.len();
    out.extend_from_slice(&central);
    out.extend_from_slice(&END_SIG.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&le16(files.len()));
    out.extend_from_slice(&le16(files.len()));
    out.extend_from_slice(&le32(central.len()));
    out.extend_from_slice(&le32(offset));
    out.extend_from_slice(&[0, 0]);
    out
}

/// Construit une archive (tests) : fichiers stockés si `deflate` est faux.
#[cfg(test)]
pub fn build(files: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
    use std::io::Write;
    if !deflate {
        return write(files);
    }
    let packed: Vec<Packed<'_>> = files
        .iter()
        .map(|&(name, content)| {
            let mut enc =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(content).unwrap();
            Packed {
                name,
                data: enc.finish().unwrap(),
                method: 8,
                crc: 0,
                size: content.len(),
            }
        })
        .collect();
    assemble(&packed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_stored_and_deflated_entries() {
        for deflate in [false, true] {
            let zip = build(&[("a.txt", b"hello"), ("b.ini", b"x=1\n")], deflate);
            let files = entries(&zip).unwrap();
            assert_eq!(files[0], ("a.txt".into(), b"hello".to_vec()));
            assert_eq!(files[1].1, b"x=1\n");
        }
    }

    #[test]
    fn rejects_garbage_and_truncation() {
        assert!(entries(b"not a zip").is_err());
        let zip = build(&[("a.txt", b"hello world")], false);
        assert!(entries(&zip[..zip.len() - 3]).is_err());
        assert!(entries(&zip[30..]).is_err());
    }
}
