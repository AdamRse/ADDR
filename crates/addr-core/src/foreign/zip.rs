//! Lecture minimale d'une archive zip (exports `.ckb` de ckb-next) : fichiers stockés ou
//! compressés en deflate, sans chiffrement. Tailles bornées pour ne pas exploser en mémoire.

use std::io::Read;

/// Taille maximale d'un fichier décompressé.
const MAX_ENTRY: usize = 16 * 1024 * 1024;
/// Nombre maximal de fichiers lus.
const MAX_ENTRIES: usize = 64;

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

/// Construit une archive (tests) : fichiers stockés si `deflate` est faux.
#[cfg(test)]
pub fn build(files: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
    use std::io::Write;
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, content) in files {
        let data = if deflate {
            let mut enc =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            enc.write_all(content).unwrap();
            enc.finish().unwrap()
        } else {
            content.to_vec()
        };
        let method: u16 = if deflate { 8 } else { 0 };
        // Champs communs : méthode, heure, date, crc (non vérifié), tailles, nom, extra.
        let mut common = Vec::new();
        common.extend_from_slice(&method.to_le_bytes());
        common.extend_from_slice(&[0; 8]);
        common.extend_from_slice(&(data.len() as u32).to_le_bytes());
        common.extend_from_slice(&(content.len() as u32).to_le_bytes());
        common.extend_from_slice(&(name.len() as u16).to_le_bytes());
        common.extend_from_slice(&[0, 0]);
        central.extend_from_slice(&CENTRAL_SIG.to_le_bytes());
        central.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
        central.extend_from_slice(&common);
        central.extend_from_slice(&[0; 6]); // commentaire, disque, attributs internes
        central.extend_from_slice(&[0; 4]); // attributs externes
        central.extend_from_slice(&(out.len() as u32).to_le_bytes());
        central.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&LOCAL_SIG.to_le_bytes());
        out.extend_from_slice(&[20, 0, 0, 0]);
        out.extend_from_slice(&common);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&data);
    }
    let offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&END_SIG.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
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
