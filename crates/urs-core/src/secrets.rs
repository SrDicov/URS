//! Tokenización reversible de secretos sobre el grafo canónico.
//!
//! `redact_graph` sustituye cadenas con pinta de secreto (`sk-...`, `ghp_...`,
//! `Bearer ...`, `api_key=...`, ...) por tokens `{{urs-secret:<id>}}` y guarda
//! el mapa cifrado (`SecretMap`) fuera del grafo. `unredact_graph` verifica el
//! MAC y restaura exactamente el texto original.
//!
//! La clave sale del entorno (`URS_SECRET_KEY`) o de un archivo (se lee tal cual).
//! Cifrado: XOR con flujo SHA-256(key||id||contador) + MAC SHA-256(key||id||texto).
//! ponytail: SHA-256 propio (~80 líneas) para no añadir dependencias; upgrade =
//! crate `chacha20poly1305` cuando el modelo de amenaza exija AEAD estándar.

use crate::{CanonicalGraph, UrsError};
use serde::{Deserialize, Serialize};
use std::path::Path;

const TOKEN_PREFIX: &str = "{{urs-secret:";
const TOKEN_SUFFIX: &str = "}}";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretEntry {
    pub id: String,
    pub ct: String,
    pub mac: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SecretMap {
    pub version: u32,
    pub entries: Vec<SecretEntry>,
}

/// SHA-256 mínimo (FIPS 180-4), sin dependencias.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, c) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    for pair in s.as_bytes().as_chunks::<2>().0 {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push(((hi << 4) | lo) as u8);
    }
    Some(out)
}

fn keystream(key: &[u8], id: &str, len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 32);
    let mut counter: u32 = 0;
    while out.len() < len {
        let mut buf = Vec::with_capacity(key.len() + 32);
        buf.extend_from_slice(b"urs-secret-v1");
        buf.extend_from_slice(key);
        buf.extend_from_slice(id.as_bytes());
        buf.extend_from_slice(&counter.to_be_bytes());
        out.extend_from_slice(&sha256(&buf));
        counter = counter.wrapping_add(1);
    }
    out.truncate(len);
    out
}

fn secret_id(key: &[u8], plain: &str) -> String {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"urs-id-v1");
    buf.extend_from_slice(key);
    buf.extend_from_slice(plain.as_bytes());
    hex(&sha256(&buf)[..8])
}

fn mac_for(key: &[u8], id: &str, plain: &[u8]) -> String {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"urs-mac-v1");
    buf.extend_from_slice(key);
    buf.extend_from_slice(id.as_bytes());
    buf.extend_from_slice(plain);
    hex(&sha256(&buf))
}

fn encrypt(key: &[u8], id: &str, plain: &[u8]) -> String {
    let ks = keystream(key, id, plain.len());
    let ct: Vec<u8> = plain.iter().zip(&ks).map(|(p, k)| p ^ k).collect();
    hex(&ct)
}

fn decrypt(key: &[u8], id: &str, ct_hex: &str) -> Result<Vec<u8>, UrsError> {
    let ct = unhex(ct_hex).ok_or(UrsError::Validation {
        msg: "secrets: ciphertext hex invalido".into(),
    })?;
    let ks = keystream(key, id, ct.len());
    Ok(ct.iter().zip(&ks).map(|(c, k)| c ^ k).collect())
}

/// Rangos `(inicio, fin)` de bytes con pinta de secreto en `s`.
fn find_secrets(s: &str) -> Vec<(usize, usize)> {
    let bytes = s.as_bytes();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let is_tok = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~');
    let mut i = 0;
    while i < bytes.len() {
        if !s.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let rest = &s[i..];
        let prefix = ["sk-", "ghp_", "gho_", "xoxb-", "xoxp-", "AKIA"]
            .iter()
            .find(|p| rest.starts_with(**p));
        if let Some(p) = prefix {
            let mut j = i + p.len();
            while j < bytes.len() && is_tok(bytes[j]) {
                j += 1;
            }
            if j - i >= p.len() + 6 {
                spans.push((i, j));
                i = j;
                continue;
            }
        }
        if rest.starts_with("Bearer ") {
            let mut j = i + 7;
            while j < bytes.len() && !bytes[j].is_ascii_whitespace() && bytes[j] != b'"' {
                j += 1;
            }
            if j - (i + 7) >= 6 {
                spans.push((i + 7, j));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    // Pares clave=valor o "clave":"valor" para nombres sensibles.
    const KEYS: [&str; 6] = [
        "api_key",
        "apikey",
        "api-key",
        "password",
        "client_secret",
        "access_token",
    ];
    let lower = s.to_ascii_lowercase();
    for k in KEYS {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(k) {
            let start = from + pos + k.len();
            let mut j = start;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'"' | b'\'' | b':' | b'=') {
                j += 1;
            }
            let quote = bytes.get(j).copied().filter(|b| *b == b'"' || *b == b'\'');
            if quote.is_some() {
                j += 1;
            }
            let vstart = j;
            while j < bytes.len() {
                let b = bytes[j];
                if Some(b) == quote {
                    break;
                }
                if quote.is_none() && (b.is_ascii_whitespace() || matches!(b, b',' | b'}' | b']')) {
                    break;
                }
                j += 1;
            }
            if j - vstart >= 4 && !spans.iter().any(|(a, b)| *a <= vstart && vstart < *b) {
                spans.push((vstart, j));
            }
            from = j.max(start);
        }
    }
    spans.sort_unstable();
    spans.dedup();
    spans
}

fn redact_text(s: &str, key: &[u8], map: &mut SecretMap) -> String {
    let spans = find_secrets(s);
    if spans.is_empty() {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (a, b) in spans {
        if a < last {
            continue;
        }
        let secret = &s[a..b];
        let id = secret_id(key, secret);
        let token = format!("{TOKEN_PREFIX}{id}{TOKEN_SUFFIX}");
        out.push_str(&s[last..a]);
        out.push_str(&token);
        last = b;
        if !map.entries.iter().any(|e| e.id == id) {
            let mac = mac_for(key, &id, secret.as_bytes());
            map.entries.push(SecretEntry {
                id: id.clone(),
                ct: encrypt(key, &id, secret.as_bytes()),
                mac,
            });
        }
    }
    out.push_str(&s[last..]);
    out
}

fn unredact_text(s: &str, key: &[u8], map: &SecretMap) -> Result<String, UrsError> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find(TOKEN_PREFIX) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos + TOKEN_PREFIX.len()..];
        let Some(end) = after.find(TOKEN_SUFFIX) else {
            return Err(UrsError::Validation {
                msg: "secrets: token sin cierre".into(),
            });
        };
        let id = &after[..end];
        let entry =
            map.entries
                .iter()
                .find(|e| e.id == id)
                .ok_or_else(|| UrsError::Validation {
                    msg: format!("secrets: id {id} no existe en el mapa"),
                })?;
        let plain = decrypt(key, id, &entry.ct)?;
        if mac_for(key, id, &plain) != entry.mac {
            return Err(UrsError::Validation {
                msg: format!("secrets: MAC invalido para {id} (clave incorrecta o mapa alterado)"),
            });
        }
        let text = String::from_utf8(plain).map_err(|e| UrsError::Validation {
            msg: format!("secrets: plaintext no UTF-8: {e}"),
        })?;
        out.push_str(&text);
        rest = &after[end + TOKEN_SUFFIX.len()..];
    }
    out.push_str(rest);
    Ok(out)
}

fn redact_json(v: &mut serde_json::Value, key: &[u8], map: &mut SecretMap) {
    match v {
        serde_json::Value::String(s) => *s = redact_text(s, key, map),
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| redact_json(x, key, map)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| redact_json(x, key, map)),
        _ => {}
    }
}

fn unredact_json(v: &mut serde_json::Value, key: &[u8], map: &SecretMap) -> Result<(), UrsError> {
    match v {
        serde_json::Value::String(s) => *s = unredact_text(s, key, map)?,
        serde_json::Value::Array(a) => {
            for x in a {
                unredact_json(x, key, map)?;
            }
        }
        serde_json::Value::Object(o) => {
            for x in o.values_mut() {
                unredact_json(x, key, map)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Redacta secretos de todos los nodos (texto, argumentos, extensiones).
pub fn redact_graph(graph: &mut CanonicalGraph, key: &[u8]) -> Result<SecretMap, UrsError> {
    if key.is_empty() {
        return Err(UrsError::Validation {
            msg: "secrets: clave vacia".into(),
        });
    }
    let mut map = SecretMap {
        version: 1,
        entries: Vec::new(),
    };
    for node in &mut graph.nodes {
        for c in &mut node.content {
            if let Some(t) = &mut c.text {
                *t = redact_text(t, key, &mut map);
            }
            if let Some(a) = &mut c.arguments {
                redact_json(a, key, &mut map);
            }
        }
        redact_json(&mut node.extensions, key, &mut map);
    }
    Ok(map)
}

/// Revierte `redact_graph`; falla si la clave no cuadra o el mapa fue alterado.
pub fn unredact_graph(
    graph: &mut CanonicalGraph,
    key: &[u8],
    map: &SecretMap,
) -> Result<(), UrsError> {
    if key.is_empty() {
        return Err(UrsError::Validation {
            msg: "secrets: clave vacia".into(),
        });
    }
    for node in &mut graph.nodes {
        for c in &mut node.content {
            if let Some(t) = &mut c.text {
                *t = unredact_text(t, key, map)?;
            }
            if let Some(a) = &mut c.arguments {
                unredact_json(a, key, map)?;
            }
        }
        unredact_json(&mut node.extensions, key, map)?;
    }
    Ok(())
}

pub fn save_map(path: &Path, map: &SecretMap) -> Result<(), UrsError> {
    let body = serde_json::to_string_pretty(map).map_err(|e| UrsError::Schema {
        field: "secrets.map.json",
        msg: e.to_string(),
    })?;
    std::fs::write(path, body).map_err(|e| UrsError::Io {
        path: path.to_path_buf(),
        source: e,
    })
}

pub fn load_map(path: &Path) -> Result<SecretMap, UrsError> {
    let body = std::fs::read_to_string(path).map_err(|e| UrsError::Io {
        path: path.to_path_buf(),
        source: e,
    })?;
    serde_json::from_str(&body).map_err(|e| UrsError::Parse {
        line: 1,
        msg: e.to_string(),
    })
}

/// Lee la clave de `URS_SECRET_KEY` o del archivo indicado (se recorta `\n` final).
pub fn load_key(key_file: Option<&Path>) -> Result<Vec<u8>, UrsError> {
    if let Some(p) = key_file {
        let s = std::fs::read_to_string(p).map_err(|e| UrsError::Io {
            path: p.to_path_buf(),
            source: e,
        })?;
        let k = s.trim_end_matches(['\n', '\r']);
        if k.is_empty() {
            return Err(UrsError::Validation {
                msg: "secrets: archivo de clave vacio".into(),
            });
        }
        return Ok(k.as_bytes().to_vec());
    }
    match std::env::var("URS_SECRET_KEY") {
        Ok(v) if !v.is_empty() => Ok(v.into_bytes()),
        _ => Err(UrsError::Validation {
            msg: "secrets: define URS_SECRET_KEY o pasa --key-file".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_vectors() {
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn redact_unredact_roundtrip() {
        let key = b"clave-de-prueba";
        let text = "usa sk-abcDEF123456 y Bearer tok_1234567890 con api_key=\"supersecreta\" fin";
        let mut map = SecretMap::default();
        let red = redact_text(text, key, &mut map);
        assert!(!red.contains("sk-abcDEF123456"), "token redactado: {red}");
        assert!(!red.contains("tok_1234567890"));
        assert!(!red.contains("supersecreta"));
        assert_eq!(map.entries.len(), 3, "3 secretos mapeados");
        let back = match unredact_text(&red, key, &map) {
            Ok(v) => v,
            Err(e) => panic!("unredact: {e}"),
        };
        assert_eq!(back, text);
        // clave incorrecta -> MAC invalido
        assert!(unredact_text(&red, b"otra-clave", &map).is_err());
    }

    #[test]
    fn accented_text_boundaries_safe() {
        let key = b"k";
        let mut map = SecretMap::default();
        let text = "señal óptima sk-abcdefgh12345678 ñ";
        let red = redact_text(text, key, &mut map);
        assert!(!red.contains("sk-abcdefgh12345678"));
        let restored = match unredact_text(&red, key, &map) {
            Ok(v) => v,
            Err(e) => panic!("unredact: {e}"),
        };
        assert_eq!(restored, text);
    }
}
