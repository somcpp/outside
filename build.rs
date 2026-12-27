//! Embeds assets/icon.ico in the exe by writing a small COFF object with a
//! .rsrc section, so no resource compiler has to be installed.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let ico = fs::read("assets/icon.ico").expect("assets/icon.ico is missing");
    let r16 = |o: usize| u16::from_le_bytes([ico[o], ico[o + 1]]);
    let r32 = |o: usize| u32::from_le_bytes([ico[o], ico[o + 1], ico[o + 2], ico[o + 3]]) as usize;
    let n = r16(4) as usize;

    // Leaves: (type, id, bytes). Group icon entries point at the icon ids.
    let mut group = ico[..6].to_vec();
    let mut icons = vec![];
    for i in 0..n {
        let e = 6 + i * 16;
        group.extend_from_slice(&ico[e..e + 12]);
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes());
        icons.push((i as u32 + 1, ico[r32(e + 12)..r32(e + 12) + r32(e + 8)].to_vec()));
    }
    let types = [(3u32, icons), (14u32, vec![(1u32, group)])];

    const SUB: u32 = 0x8000_0000;
    let dir = |out: &mut Vec<u8>, count: usize| {
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(count as u16).to_le_bytes());
    };
    let put = |out: &mut Vec<u8>, v: u32| out.extend_from_slice(&v.to_le_bytes());
    let leaves: usize = types.iter().map(|t| t.1.len()).sum();
    let root = 16 + 8 * types.len();
    let names = types.iter().map(|t| 16 + 8 * t.1.len()).sum::<usize>();
    let langs = root + names;
    let entries = langs + 24 * leaves;
    let mut data_at = entries + 16 * leaves;

    let mut s = vec![];
    dir(&mut s, types.len());
    let mut at = root;
    for t in &types {
        put(&mut s, t.0);
        put(&mut s, at as u32 | SUB);
        at += 16 + 8 * t.1.len();
    }
    let mut leaf = 0;
    for t in &types {
        dir(&mut s, t.1.len());
        for l in &t.1 {
            put(&mut s, l.0);
            put(&mut s, (langs + 24 * leaf) as u32 | SUB);
            leaf += 1;
        }
    }
    for i in 0..leaves {
        dir(&mut s, 1);
        put(&mut s, 1033);
        put(&mut s, (entries + 16 * i) as u32);
    }
    let mut blob = vec![];
    let mut relocs = vec![];
    for l in types.iter().flat_map(|t| &t.1) {
        relocs.push(s.len() as u32);
        put(&mut s, data_at as u32);
        put(&mut s, l.1.len() as u32);
        put(&mut s, 0);
        put(&mut s, 0);
        let mut d = l.1.clone();
        d.resize(d.len().div_ceil(8) * 8, 0);
        data_at += d.len();
        blob.extend(d);
    }
    s.extend(blob);

    let raw = 60usize;
    let rel = raw + s.len();
    let sym = rel + 10 * relocs.len();
    let mut o = vec![];
    o.extend_from_slice(&0x8664u16.to_le_bytes());
    o.extend_from_slice(&1u16.to_le_bytes());
    for v in [0, sym as u32, 1, 0] {
        put(&mut o, v);
    }
    o.extend_from_slice(b".rsrc\0\0\0");
    for v in [0, 0, s.len() as u32, raw as u32, rel as u32, 0, relocs.len() as u32, 0x4030_0040] {
        put(&mut o, v);
    }
    o.extend(s);
    for r in relocs {
        put(&mut o, r);
        put(&mut o, 0);
        o.extend_from_slice(&3u16.to_le_bytes()); // IMAGE_REL_AMD64_ADDR32NB
    }
    o.extend_from_slice(b".rsrc\0\0\0");
    put(&mut o, 0);
    o.extend_from_slice(&1u16.to_le_bytes());
    o.extend_from_slice(&0u16.to_le_bytes());
    o.extend_from_slice(&[3, 0]);
    put(&mut o, 4);

    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("icon.o");
    fs::write(&path, o).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
