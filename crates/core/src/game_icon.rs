//! Read-only discovery of the local *Casualties: Unknown* icon from the user's game install.
//!
//! Priority:
//! 1. Embedded `RT_ICON` resource inside `CasualtiesUnknown.exe` (PNG or 32-bit BGRA DIB),
//!    cached as a PNG under Cuprum's own `<app_data>/cache/game-icon.png`.
//! 2. Steam local `appcache/librarycache/<app_id>_icon.jpg` when installed via Steam.
//! 3. `<game_root>/CasualtiesUnknown_Data/Resources/UnityPlayer.png`.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use flate2::Compression;
use flate2::write::ZlibEncoder;

use crate::atomic;
use crate::paths::find_child;
use crate::steam;

const MAX_RSRC_BYTES: usize = 16 * 1024 * 1024;
const MAX_ICON_BYTES: usize = 4 * 1024 * 1024;
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const RT_ICON: u32 = 3;

/// Locates or extracts the game icon for `game_root` without mutating the game directory.
pub fn resolve_game_icon(game_root: &Path, app_data: &Path) -> Option<PathBuf> {
    if let Some(exe) = find_child(game_root, "CasualtiesUnknown.exe")
        && let Some(cached) = extract_pe_icon_cached(&exe, app_data)
    {
        return Some(cached);
    }
    if let Some(steam_icon) = find_steam_cached_icon(game_root) {
        return Some(steam_icon);
    }
    find_unity_player_png(game_root)
}

fn find_unity_player_png(game_root: &Path) -> Option<PathBuf> {
    let data = find_child(game_root, "CasualtiesUnknown_Data")?;
    let resources = find_child(&data, "Resources")?;
    let icon = find_child(&resources, "UnityPlayer.png")?;
    icon.is_file().then_some(icon)
}

fn find_steam_cached_icon(game_root: &Path) -> Option<PathBuf> {
    let app_id = steam::app_id_for_game(game_root)?;
    let flat_name = format!("{app_id}_icon.jpg");
    for root in steam::candidate_roots() {
        let Some(cache) =
            find_child(&root, "appcache").and_then(|dir| find_child(&dir, "librarycache"))
        else {
            continue;
        };
        if let Some(flat) = find_child(&cache, &flat_name)
            && flat.is_file()
        {
            return Some(flat);
        }
        if let Some(app_dir) = find_child(&cache, &app_id)
            && app_dir.is_dir()
            && let Some(icon) =
                find_child(&app_dir, "icon.jpg").or_else(|| find_child(&app_dir, "icon.png"))
            && icon.is_file()
        {
            return Some(icon);
        }
    }
    None
}

fn extract_pe_icon_cached(exe: &Path, app_data: &Path) -> Option<PathBuf> {
    let meta = fs::metadata(exe).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    let stamp = format!("{}\n{}\n{mtime}\n", exe.display(), meta.len());

    let cache_dir = app_data.join("cache");
    let icon_path = cache_dir.join("game-icon.png");
    let stamp_path = cache_dir.join("game-icon.stamp");
    if icon_path.is_file()
        && fs::read_to_string(&stamp_path).ok().as_deref() == Some(stamp.as_str())
    {
        return Some(icon_path);
    }

    let png = extract_pe_icon_png(exe)?;
    fs::create_dir_all(&cache_dir).ok()?;
    atomic::replace(&icon_path, &png).ok()?;
    let _ = atomic::replace(&stamp_path, stamp.as_bytes());
    Some(icon_path)
}

fn extract_pe_icon_png(exe: &Path) -> Option<Vec<u8>> {
    let mut file = File::open(exe).ok()?;
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos).ok()?;
    if &dos[0..2] != b"MZ" {
        return None;
    }
    let pe_offset = u64::from(read_u32(&dos, 0x3C)?);
    file.seek(SeekFrom::Start(pe_offset)).ok()?;

    let mut pe_head = [0u8; 24];
    file.read_exact(&mut pe_head).ok()?;
    if &pe_head[0..4] != b"PE\0\0" {
        return None;
    }
    let num_sections = usize::from(read_u16(&pe_head, 6)?);
    let opt_size = usize::from(read_u16(&pe_head, 20)?);
    if num_sections == 0 || num_sections > 96 || opt_size > 4096 {
        return None;
    }

    let mut opt = vec![0u8; opt_size];
    file.read_exact(&mut opt).ok()?;
    let magic = read_u16(&opt, 0)?;
    let data_dir_offset = match magic {
        0x010B => 96,  // PE32
        0x020B => 112, // PE32+
        _ => return None,
    };
    let rsrc_dir_rva = read_u32(&opt, data_dir_offset + 2 * 8)?;
    if rsrc_dir_rva == 0 {
        return None;
    }

    let mut sections = vec![0u8; num_sections * 40];
    file.read_exact(&mut sections).ok()?;
    let mut rsrc_section = None;
    for chunk in sections.as_chunks::<40>().0 {
        let virtual_size = read_u32(chunk, 8)?;
        let virtual_address = read_u32(chunk, 12)?;
        let raw_size = read_u32(chunk, 16)?;
        let raw_offset = read_u32(chunk, 20)?;
        let span = virtual_size.max(raw_size);
        if rsrc_dir_rva >= virtual_address && rsrc_dir_rva < virtual_address.saturating_add(span) {
            rsrc_section = Some((virtual_address, raw_offset, raw_size));
            break;
        }
    }
    let (section_rva, raw_offset, raw_size) = rsrc_section?;
    let raw_len = usize::try_from(raw_size).ok()?;
    if raw_len == 0 || raw_len > MAX_RSRC_BYTES {
        return None;
    }
    let rsrc_delta = usize::try_from(rsrc_dir_rva.checked_sub(section_rva)?).ok()?;

    file.seek(SeekFrom::Start(u64::from(raw_offset))).ok()?;
    let mut section_bytes = vec![0u8; raw_len];
    file.read_exact(&mut section_bytes).ok()?;
    let rsrc = section_bytes.get(rsrc_delta..)?;

    extract_largest_rt_icon_png(rsrc, rsrc_dir_rva)
}

fn extract_largest_rt_icon_png(rsrc: &[u8], rsrc_rva: u32) -> Option<Vec<u8>> {
    let type_dir = find_directory_id(rsrc, 0, RT_ICON)?;
    let mut best_png: Option<&[u8]> = None;
    let mut best_dib: Option<(u32, &[u8])> = None;

    for icon_subdir in directory_children(rsrc, type_dir) {
        for data_entry in directory_leaf_entries(rsrc, icon_subdir) {
            let data_rva = read_u32(rsrc, data_entry)?;
            let data_size = usize::try_from(read_u32(rsrc, data_entry + 4)?).ok()?;
            if data_size == 0 || data_size > MAX_ICON_BYTES {
                continue;
            }
            let offset = usize::try_from(data_rva.checked_sub(rsrc_rva)?).ok()?;
            let payload = rsrc.get(offset..offset.checked_add(data_size)?)?;
            if payload.starts_with(&PNG_SIGNATURE) {
                if best_png.is_none_or(|prev| payload.len() > prev.len()) {
                    best_png = Some(payload);
                }
            } else if let Some(score) = dib_32bit_score(payload)
                && best_dib.is_none_or(|(prev, _)| score > prev)
            {
                best_dib = Some((score, payload));
            }
        }
    }

    if let Some(png) = best_png {
        return Some(png.to_vec());
    }
    let (_, dib) = best_dib?;
    dib_32bit_to_png(dib)
}

fn find_directory_id(rsrc: &[u8], dir_offset: usize, target_id: u32) -> Option<usize> {
    let named = usize::from(read_u16(rsrc, dir_offset + 12)?);
    let ids = usize::from(read_u16(rsrc, dir_offset + 14)?);
    let entries_start = dir_offset.checked_add(16)?;
    for i in named..named.checked_add(ids)? {
        let entry = entries_start.checked_add(i.checked_mul(8)?)?;
        let id = read_u32(rsrc, entry)?;
        let value = read_u32(rsrc, entry + 4)?;
        if id == target_id && value & 0x8000_0000 != 0 {
            return usize::try_from(value & 0x7FFF_FFFF).ok();
        }
    }
    None
}

fn directory_children(rsrc: &[u8], dir_offset: usize) -> Vec<usize> {
    let Some(named) = read_u16(rsrc, dir_offset + 12).map(usize::from) else {
        return Vec::new();
    };
    let Some(ids) = read_u16(rsrc, dir_offset + 14).map(usize::from) else {
        return Vec::new();
    };
    let total = named.saturating_add(ids).min(256);
    let Some(entries_start) = dir_offset.checked_add(16) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let Some(entry) = entries_start.checked_add(i * 8) else {
            break;
        };
        let Some(value) = read_u32(rsrc, entry + 4) else {
            break;
        };
        if value & 0x8000_0000 != 0
            && let Ok(sub) = usize::try_from(value & 0x7FFF_FFFF)
        {
            out.push(sub);
        }
    }
    out
}

fn directory_leaf_entries(rsrc: &[u8], dir_offset: usize) -> Vec<usize> {
    let Some(named) = read_u16(rsrc, dir_offset + 12).map(usize::from) else {
        return Vec::new();
    };
    let Some(ids) = read_u16(rsrc, dir_offset + 14).map(usize::from) else {
        return Vec::new();
    };
    let total = named.saturating_add(ids).min(64);
    let Some(entries_start) = dir_offset.checked_add(16) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let Some(entry) = entries_start.checked_add(i * 8) else {
            break;
        };
        let Some(value) = read_u32(rsrc, entry + 4) else {
            break;
        };
        if value & 0x8000_0000 == 0
            && let Ok(leaf) = usize::try_from(value)
        {
            out.push(leaf);
        }
    }
    out
}

fn dib_32bit_score(dib: &[u8]) -> Option<u32> {
    if dib.len() < 40 || read_u32(dib, 0)? != 40 {
        return None;
    }
    let width = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let height_doubled = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    let planes = read_u16(dib, 12)?;
    let bpp = read_u16(dib, 14)?;
    let compression = read_u32(dib, 16)?;
    if width <= 0 || height_doubled <= 0 || planes != 1 || bpp != 32 || compression != 0 {
        return None;
    }
    let height = height_doubled / 2;
    if width > 512 || height <= 0 || height > 512 {
        return None;
    }
    let pixels_bytes = usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(4)?;
    (dib.len() >= 40 + pixels_bytes).then_some((width as u32) * (height as u32))
}

fn dib_32bit_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    let width = usize::try_from(i32::from_le_bytes(dib.get(4..8)?.try_into().ok()?)).ok()?;
    let height = usize::try_from(i32::from_le_bytes(dib.get(8..12)?.try_into().ok()?) / 2).ok()?;
    let row_bytes = width.checked_mul(4)?;
    let pixels = dib.get(40..40 + row_bytes.checked_mul(height)?)?;

    let mut raw = Vec::with_capacity((row_bytes + 1) * height);
    for y in 0..height {
        // DIB icons store scanlines bottom-up in BGRA order.
        let src_row = (height - 1 - y) * row_bytes;
        raw.push(0); // PNG filter type 0 (None)
        for bgra in pixels[src_row..src_row + row_bytes].as_chunks::<4>().0 {
            raw.extend_from_slice(&[bgra[2], bgra[1], bgra[0], bgra[3]]);
        }
    }

    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(&raw).ok()?;
    let compressed = encoder.finish().ok()?;

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&(width as u32).to_be_bytes());
    ihdr[4..8].copy_from_slice(&(height as u32).to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0;
    ihdr[11] = 0;
    ihdr[12] = 0;

    let mut png = Vec::with_capacity(64 + compressed.len());
    png.extend_from_slice(&PNG_SIGNATURE);
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &compressed);
    write_png_chunk(&mut png, b"IEND", &[]);
    Some(png)
}

fn write_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in kind.iter().chain(data.iter()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::temp_dir;

    fn build_minimal_rsrc_with_icon(payload: &[u8]) -> (Vec<u8>, u32) {
        let rsrc_rva = 0x2000u32;
        // Root dir (24 bytes) -> Icon name dir (24 bytes) -> Lang dir (24 bytes) -> Data entry (16 bytes) -> payload
        let mut rsrc = vec![0u8; 88 + payload.len()];
        // Root directory: 0 named, 1 id (RT_ICON = 3 -> subdir at 24)
        rsrc[14..16].copy_from_slice(&1u16.to_le_bytes());
        rsrc[16..20].copy_from_slice(&RT_ICON.to_le_bytes());
        rsrc[20..24].copy_from_slice(&(0x8000_0000u32 | 24).to_le_bytes());
        // Name directory at 24: 1 id (1 -> subdir at 48)
        rsrc[24 + 14..24 + 16].copy_from_slice(&1u16.to_le_bytes());
        rsrc[24 + 16..24 + 20].copy_from_slice(&1u32.to_le_bytes());
        rsrc[24 + 20..24 + 24].copy_from_slice(&(0x8000_0000u32 | 48).to_le_bytes());
        // Language directory at 48: 1 id (1033 -> leaf at 72)
        rsrc[48 + 14..48 + 16].copy_from_slice(&1u16.to_le_bytes());
        rsrc[48 + 16..48 + 20].copy_from_slice(&1033u32.to_le_bytes());
        rsrc[48 + 20..48 + 24].copy_from_slice(&72u32.to_le_bytes());
        // Data entry at 72: data_rva = rsrc_rva + 88, size = payload.len()
        rsrc[72..76].copy_from_slice(&(rsrc_rva + 88).to_le_bytes());
        rsrc[76..80].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        rsrc[88..].copy_from_slice(payload);
        (rsrc, rsrc_rva)
    }

    #[test]
    fn extracts_embedded_png_icon_from_rsrc_directory() {
        let mut fake_png = PNG_SIGNATURE.to_vec();
        fake_png.extend_from_slice(&[1, 2, 3, 4]);
        let (rsrc, rva) = build_minimal_rsrc_with_icon(&fake_png);
        assert_eq!(extract_largest_rt_icon_png(&rsrc, rva), Some(fake_png));
    }

    #[test]
    fn converts_32bit_bgra_dib_icon_to_valid_png() {
        let mut dib = vec![0u8; 40 + 4 * 4];
        dib[0..4].copy_from_slice(&40u32.to_le_bytes());
        dib[4..8].copy_from_slice(&2i32.to_le_bytes());
        dib[8..12].copy_from_slice(&4i32.to_le_bytes()); // doubled height for icon DIB
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        // Bottom row pixel (BGRA: B=10, G=20, R=30, A=255)
        dib[40..44].copy_from_slice(&[10, 20, 30, 255]);
        let (rsrc, rva) = build_minimal_rsrc_with_icon(&dib);
        let png = extract_largest_rt_icon_png(&rsrc, rva).expect("dib converted to png");
        assert!(png.starts_with(&PNG_SIGNATURE));
        assert_eq!(&png[12..16], b"IHDR");
    }

    #[test]
    fn falls_back_to_unity_player_png_in_game_folder() {
        let root = temp_dir("game-icon-fallback");
        let game = root.join("game");
        let resources = game.join("CasualtiesUnknown_Data").join("Resources");
        fs::create_dir_all(&resources).unwrap();
        let expected = resources.join("UnityPlayer.png");
        fs::write(&expected, PNG_SIGNATURE).unwrap();
        assert_eq!(resolve_game_icon(&game, &root.join("data")), Some(expected));
        let _ = fs::remove_dir_all(&root);
    }
}
