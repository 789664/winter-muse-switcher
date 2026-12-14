// Generates icons/icon.png at build time if missing. The repository is
// maintained through an API that cannot push binary files, so the icon
// is produced from source instead of committed. A minimal valid PNG
// (solid colour) is written; replace with real artwork before release.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}
fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_data = kind.to_vec();
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
}
fn valid_png(path: &std::path::Path) -> bool {
    // A stale/corrupt placeholder left in the tree must not be reused:
    // require non-zero size and a correct PNG signature.
    match std::fs::read(path) {
        Ok(bytes) => bytes.len() > 8 && bytes[..8] == *b"\x89PNG\r\n\x1a\n",
        Err(_) => false,
    }
}
fn write_icon() {
    let dir = std::path::Path::new("icons");
    std::fs::create_dir_all(dir).expect("create icons dir for placeholder icon");
    let path = dir.join("icon.png");
    let ico_path = dir.join("icon.ico");
    if valid_png(&path) && ico_path.exists() { return; }
    // 512x512 RGBA, stored (uncompressed) zlib blocks.
    let (w, h) = (512u32, 512u32);
    let mut raw = Vec::new();
    for _ in 0..h {
        raw.push(0u8);
        for _ in 0..w { raw.extend_from_slice(&[30, 60, 110, 255]); }
    }
    let mut zlib = vec![0x78, 0x01];
    let mut rest = &raw[..];
    while !rest.is_empty() {
        let n = rest.len().min(65535);
        zlib.push(if n == rest.len() { 1 } else { 0 });
        zlib.extend_from_slice(&(n as u16).to_le_bytes());
        zlib.extend_from_slice(&(!(n as u16)).to_le_bytes());
        zlib.extend_from_slice(&rest[..n]);
        rest = &rest[n..];
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw { a = (a + x as u32) % 65521; b = (b + a) % 65521; }
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib);
    chunk(&mut png, b"IEND", &[]);
    std::fs::write(&path, &png).expect("write placeholder icons/icon.png");
    // Windows resource compilation (tauri-build) also requires
    // icons/icon.ico. An ICO may embed a PNG directly (Vista+), so wrap
    // the same PNG: ICONDIR + one ICONDIRENTRY + PNG payload. The ICO
    // width/height bytes cannot hold 512 (0 means 256 in the ICO spec),
    // so they are written as 0; the embedded PNG carries the real size.
    if !ico_path.exists() {
        let mut ico = Vec::new();
        ico.extend_from_slice(&[0, 0, 1, 0, 1, 0]); // reserved, type=icon, count=1
        ico.push(0); // width: 0 = >=256 per ICO spec
        ico.push(0); // height: 0 = >=256 per ICO spec
        ico.extend_from_slice(&[0, 0]); // palette colours, reserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // colour planes
        ico.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        ico.extend_from_slice(&(png.len() as u32).to_le_bytes());
        ico.extend_from_slice(&22u32.to_le_bytes()); // payload offset
        ico.extend_from_slice(&png);
        std::fs::write(&ico_path, ico).expect("write placeholder icons/icon.ico");
    }
}
fn main() {
    write_icon();
    tauri_build::build()
}
