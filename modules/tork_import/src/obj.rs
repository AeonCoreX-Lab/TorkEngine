//! Wavefront OBJ (+MTL) importer, native Rust.
//!
//! Supports `v`/`vt`/`vn`, faces in all four index forms
//! (`v`, `v/vt`, `v//vn`, `v/vt/vn`), negative (relative) indices,
//! polygon faces (fan-triangulated), `o`/`g` groups and `usemtl`
//! material switches — each group/material run becomes its own mesh —
//! and `mtllib` material libraries (`newmtl`, `Kd`, `d`/`Tr`, `Ns`,
//! `map_Kd`). Vertices are deduplicated per mesh on the full
//! (position, uv, normal) index tuple.
//!
//! Not supported: free-form geometry (`vp`, `curv`, `surf`), line /
//! point elements (`l`, `p`) — those lines are ignored, faces are
//! what an engine mesh needs.

use std::collections::HashMap;
use std::path::Path;

use crate::normals;
use crate::scene::{ImportError, ImportOptions, ImportResult, Material, Mesh, Node, Scene};

/// Import OBJ text. `base_dir` resolves `mtllib` references; pass
/// `None` for in-memory text (materials then keep their names with
/// default values).
#[allow(unused_assignments)] // final flush!() resets the builder
pub fn import_obj_str(
    text: &str,
    base_dir: Option<&Path>,
    options: &ImportOptions,
) -> ImportResult<Scene> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut normals_in: Vec<[f32; 3]> = Vec::new();
    let mut materials: Vec<Material> = Vec::new();
    let mut material_ids: HashMap<String, usize> = HashMap::new();

    let mut scene = Scene {
        source_format: "obj".to_string(),
        ..Scene::default()
    };

    let mut builder = MeshBuilder::default();
    let mut current_name = String::from("default");
    let mut current_material: Option<usize> = None;

    // Finish the mesh under construction, if it has any faces.
    macro_rules! flush {
        () => {
            if !builder.indices.is_empty() {
                let mesh = builder.finish(
                    std::mem::take(&mut current_name),
                    current_material,
                    &positions,
                    &uvs,
                    &normals_in,
                    options,
                );
                scene.nodes.push(Node {
                    name: mesh.name.clone(),
                    meshes: vec![scene.meshes.len()],
                    ..Node::default()
                });
                scene.meshes.push(mesh);
                builder = MeshBuilder::default();
            }
        };
    }

    for (line_no, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let keyword = parts.next().unwrap_or("");
        let args: Vec<&str> = parts.collect();
        let at = |msg: String| ImportError::Parse(format!("OBJ line {}: {msg}", line_no + 1));

        match keyword {
            "v" => positions.push(parse_vec3(&args).map_err(at)?),
            "vt" => {
                let u = parse_f32(args.first()).map_err(at)?;
                let v = parse_f32(args.get(1)).unwrap_or(0.0);
                uvs.push([u, v]);
            }
            "vn" => normals_in.push(parse_vec3(&args).map_err(at)?),
            "f" => {
                if args.len() < 3 {
                    return Err(at("face needs at least 3 vertices".into()));
                }
                let mut corners = Vec::with_capacity(args.len());
                for arg in &args {
                    corners.push(
                        parse_corner(arg, positions.len(), uvs.len(), normals_in.len())
                            .map_err(at)?,
                    );
                }
                // Fan triangulation for polygons.
                for i in 1..corners.len() - 1 {
                    for corner in [corners[0], corners[i], corners[i + 1]] {
                        let id = builder.vertex(corner);
                        builder.indices.push(id);
                    }
                }
            }
            "o" | "g" => {
                let name = args.join(" ");
                if !builder.indices.is_empty() && name != current_name {
                    flush!();
                }
                if !name.is_empty() {
                    current_name = name;
                }
            }
            "usemtl" => {
                let name = args.join(" ");
                let id = if name.is_empty() {
                    None
                } else {
                    Some(material_id(&mut materials, &mut material_ids, &name))
                };
                if !builder.indices.is_empty() && id != current_material {
                    // Same group, new material: keep the name, new mesh.
                    let keep = current_name.clone();
                    flush!();
                    current_name = keep;
                }
                current_material = id;
            }
            "mtllib" => {
                if let Some(dir) = base_dir {
                    for lib in &args {
                        let path = dir.join(lib);
                        match std::fs::read_to_string(&path) {
                            Ok(mtl) => parse_mtl(&mtl, &mut materials, &mut material_ids),
                            Err(e) => {
                                return Err(ImportError::Io(format!(
                                    "mtllib {}: {e}",
                                    path.display()
                                )))
                            }
                        }
                    }
                }
            }
            // s (smoothing group), l, p, vp, curv, surf, ... : not
            // needed for a triangle mesh; ignore rather than fail.
            _ => {}
        }
    }
    flush!();

    if scene.meshes.is_empty() {
        return Err(ImportError::Parse("OBJ contains no faces".into()));
    }
    scene.materials = materials;
    scene.validate()?;
    Ok(scene)
}

type Corner = (usize, Option<usize>, Option<usize>);

#[derive(Default)]
struct MeshBuilder {
    dedup: HashMap<Corner, u32>,
    corners: Vec<Corner>,
    indices: Vec<u32>,
}

impl MeshBuilder {
    fn vertex(&mut self, corner: Corner) -> u32 {
        if let Some(&id) = self.dedup.get(&corner) {
            return id;
        }
        let id = self.corners.len() as u32;
        self.corners.push(corner);
        self.dedup.insert(corner, id);
        id
    }

    fn finish(
        self,
        name: String,
        material: Option<usize>,
        positions: &[[f32; 3]],
        uvs: &[[f32; 2]],
        normals_in: &[[f32; 3]],
        options: &ImportOptions,
    ) -> Mesh {
        let has_uv = self.corners.iter().any(|c| c.1.is_some());
        let has_normal = self.corners.iter().any(|c| c.2.is_some());
        let mut mesh = Mesh {
            name,
            positions: self.corners.iter().map(|c| positions[c.0]).collect(),
            normals: if has_normal {
                self.corners
                    .iter()
                    .map(|c| c.2.map(|i| normals_in[i]).unwrap_or([0.0, 1.0, 0.0]))
                    .collect()
            } else {
                Vec::new()
            },
            uvs: if has_uv {
                self.corners
                    .iter()
                    .map(|c| c.1.map(|i| uvs[i]).unwrap_or([0.0, 0.0]))
                    .collect()
            } else {
                Vec::new()
            },
            indices: self.indices,
            material,
        };
        if mesh.normals.is_empty() && options.generate_normals {
            normals::generate_smooth_normals(&mut mesh);
        }
        if options.flip_uv_v {
            normals::flip_uv_v(&mut mesh);
        }
        mesh
    }
}

fn material_id(
    materials: &mut Vec<Material>,
    ids: &mut HashMap<String, usize>,
    name: &str,
) -> usize {
    if let Some(&id) = ids.get(name) {
        return id;
    }
    let id = materials.len();
    materials.push(Material {
        name: name.to_string(),
        ..Material::default()
    });
    ids.insert(name.to_string(), id);
    id
}

/// Parse an MTL library into the material table. Phong -> PBR mapping:
/// `Kd` -> base colour, `d`/`Tr` -> alpha, `Ns` shininess ->
/// roughness via sqrt(2/(Ns+2)) (the standard Blinn-Phong to GGX
/// approximation), `map_Kd` -> base colour texture.
fn parse_mtl(text: &str, materials: &mut Vec<Material>, ids: &mut HashMap<String, usize>) {
    let mut current: Option<usize> = None;
    for raw in text.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        let mut parts = line.split_whitespace();
        let (keyword, args): (&str, Vec<&str>) = match parts.next() {
            Some(k) => (k, parts.collect()),
            None => continue,
        };
        match keyword {
            "newmtl" => {
                current = Some(material_id(materials, ids, &args.join(" ")));
            }
            "Kd" => {
                if let (Some(id), Ok(rgb)) = (current, parse_vec3(&args)) {
                    materials[id].base_color[0] = rgb[0];
                    materials[id].base_color[1] = rgb[1];
                    materials[id].base_color[2] = rgb[2];
                }
            }
            "d" => {
                if let (Some(id), Ok(alpha)) = (current, parse_f32(args.first())) {
                    materials[id].base_color[3] = alpha;
                }
            }
            "Tr" => {
                if let (Some(id), Ok(transparency)) = (current, parse_f32(args.first())) {
                    materials[id].base_color[3] = 1.0 - transparency;
                }
            }
            "Ns" => {
                if let (Some(id), Ok(ns)) = (current, parse_f32(args.first())) {
                    materials[id].roughness = (2.0 / (ns.max(0.0) + 2.0)).sqrt().clamp(0.0, 1.0);
                }
            }
            "map_Kd" => {
                // Options (-s, -o, ...) precede the file name; the file
                // name is the last token.
                if let (Some(id), Some(file)) = (current, args.last()) {
                    materials[id].base_color_texture = Some((*file).to_string());
                }
            }
            _ => {}
        }
    }
}

fn parse_f32(arg: Option<&&str>) -> Result<f32, String> {
    arg.and_then(|s| s.parse::<f32>().ok())
        .ok_or_else(|| "expected a number".to_string())
}

fn parse_vec3(args: &[&str]) -> Result<[f32; 3], String> {
    Ok([
        parse_f32(args.first())?,
        parse_f32(args.get(1))?,
        parse_f32(args.get(2))?,
    ])
}

/// Resolve a 1-based (or negative relative) OBJ index.
fn resolve_index(text: &str, count: usize, what: &str) -> Result<usize, String> {
    let raw: i64 = text
        .parse()
        .map_err(|_| format!("invalid {what} index '{text}'"))?;
    let resolved = if raw > 0 {
        raw - 1
    } else if raw < 0 {
        count as i64 + raw
    } else {
        return Err(format!("{what} index 0 is invalid in OBJ"));
    };
    if resolved < 0 || resolved as usize >= count {
        return Err(format!(
            "{what} index {raw} out of range ({count} defined)"
        ));
    }
    Ok(resolved as usize)
}

fn parse_corner(
    text: &str,
    num_positions: usize,
    num_uvs: usize,
    num_normals: usize,
) -> Result<Corner, String> {
    let mut fields = text.split('/');
    let position = resolve_index(fields.next().unwrap_or(""), num_positions, "vertex")?;
    let uv = match fields.next() {
        Some("") | None => None,
        Some(s) => Some(resolve_index(s, num_uvs, "uv")?),
    };
    let normal = match fields.next() {
        Some("") | None => None,
        Some(s) => Some(resolve_index(s, num_normals, "normal")?),
    };
    Ok((position, uv, normal))
}
