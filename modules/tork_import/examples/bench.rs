//! Import bench on a generated large mesh: an N x N grid
//! (default 400x400 = 160k vertices, ~318k triangles) imported as
//! OBJ text and as GLB binary. Run:
//!   cargo run --release --example bench [grid_size]
//! With `--features assimp`, also times the Assimp backend on the
//! same OBJ written to a temp file.

use std::fmt::Write as _;
use std::time::Instant;

use tork_import::{import_glb_bytes, import_obj_str, ImportOptions};

fn grid_obj(n: usize) -> String {
    let mut text = String::with_capacity(n * n * 48);
    text.push_str("o Grid\n");
    for y in 0..n {
        for x in 0..n {
            let _ = writeln!(text, "v {x} {y} 0");
            let _ = writeln!(text, "vt {} {}", x as f32 / n as f32, y as f32 / n as f32);
        }
    }
    let idx = |x: usize, y: usize| y * n + x + 1;
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let (a, b, c, d) = (idx(x, y), idx(x + 1, y), idx(x + 1, y + 1), idx(x, y + 1));
            let _ = writeln!(text, "f {a}/{a} {b}/{b} {c}/{c} {d}/{d}");
        }
    }
    text
}

fn grid_glb(n: usize) -> Vec<u8> {
    let mut bin = Vec::new();
    for y in 0..n {
        for x in 0..n {
            for c in [x as f32, y as f32, 0.0] {
                bin.extend_from_slice(&c.to_le_bytes());
            }
        }
    }
    let pos_len = bin.len();
    for y in 0..n {
        for x in 0..n {
            for c in [x as f32 / n as f32, y as f32 / n as f32] {
                bin.extend_from_slice(&c.to_le_bytes());
            }
        }
    }
    let uv_len = bin.len() - pos_len;
    let idx_offset = bin.len();
    let mut tri_count = 0usize;
    for y in 0..n - 1 {
        for x in 0..n - 1 {
            let a = (y * n + x) as u32;
            for i in [a, a + 1, a + n as u32 + 1, a, a + n as u32 + 1, a + n as u32] {
                bin.extend_from_slice(&i.to_le_bytes());
            }
            tri_count += 2;
        }
    }
    let json = format!(
        r#"{{"asset":{{"version":"2.0"}},"meshes":[{{"name":"Grid","primitives":[{{"attributes":{{"POSITION":0,"TEXCOORD_0":1}},"indices":2}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":{},"type":"VEC3"}},{{"bufferView":1,"componentType":5126,"count":{},"type":"VEC2"}},{{"bufferView":2,"componentType":5125,"count":{},"type":"SCALAR"}}],"bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":{pos_len}}},{{"buffer":0,"byteOffset":{pos_len},"byteLength":{uv_len}}},{{"buffer":0,"byteOffset":{idx_offset},"byteLength":{}}}],"buffers":[{{"byteLength":{}}}]}}"#,
        n * n,
        n * n,
        tri_count * 3,
        bin.len() - idx_offset,
        bin.len(),
    );
    let mut json_bytes = json.into_bytes();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);
    glb
}

fn report(label: &str, bytes: usize, triangles: usize, elapsed: std::time::Duration) {
    let secs = elapsed.as_secs_f64();
    println!(
        "{label}: {:.1} MB in, {triangles} triangles, {:.1} ms ({:.2} Mtri/s)",
        bytes as f64 / 1e6,
        secs * 1e3,
        triangles as f64 / secs / 1e6,
    );
}

fn main() {
    let n: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(400);
    let options = ImportOptions::default();

    let obj = grid_obj(n);
    let start = Instant::now();
    let scene = import_obj_str(&obj, None, &options).expect("OBJ bench import");
    report("obj ", obj.len(), scene.total_triangles(), start.elapsed());
    assert_eq!(scene.total_vertices(), n * n);

    let glb = grid_glb(n);
    let start = Instant::now();
    let scene = import_glb_bytes(&glb, &options).expect("GLB bench import");
    report("glb ", glb.len(), scene.total_triangles(), start.elapsed());
    assert_eq!(scene.total_vertices(), n * n);

    #[cfg(feature = "assimp")]
    {
        let path = std::env::temp_dir().join("tork_import_bench_grid.obj");
        std::fs::write(&path, &obj).expect("write bench OBJ");
        let start = Instant::now();
        let scene =
            tork_import::import_assimp_path(&path, &options).expect("Assimp bench import");
        report(
            "assimp(obj)",
            obj.len(),
            scene.total_triangles(),
            start.elapsed(),
        );
        std::fs::remove_file(&path).ok();
    }
}
