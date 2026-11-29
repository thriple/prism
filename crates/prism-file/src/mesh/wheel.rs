//! A wheel's game version for files (brief 57 part 6): the mesh and map
//! `prism_view::wheel` makes, as a file mesh and a PNG.

use std::io::Write;

pub use prism_view::wheel::{Detail, GameWheel, NormalMap, bake, game_wheel};

use super::Mesh;

/// The game version's mesh as a file mesh (materials added by the caller).
pub fn file_mesh(g: &prism_view::wheel::Mesh) -> Mesh {
    Mesh {
        positions: g.positions.clone(),
        polygons: g.polygons.clone(),
        polygon_materials: g.polygon_materials.clone(),
        uvs: g.uvs.clone(),
        normals: g.normals.clone(),
        tangents: g.tangents.clone(),
        ..Mesh::default()
    }
}

/// A normal map as a PNG file (8-bit RGB).
pub fn png(map: &NormalMap) -> Vec<u8> {
    let row = (map.w * 3) as usize;
    let mut raw = Vec::with_capacity((row + 1) * map.h as usize);
    for r in map.rgb.chunks_exact(row.max(1)) {
        raw.push(0);
        raw.extend_from_slice(r);
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    let _ = z.write_all(&raw);
    let data = z.finish().unwrap_or_default();
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(map.w.to_be_bytes());
    ihdr.extend(map.h.to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]); // 8 bits, RGB
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &data);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(data);
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    out.extend(crc.sum().to_be_bytes());
}
