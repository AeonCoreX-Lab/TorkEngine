//! Hand-written equivalent of the code `flatc --rust` would generate
//! for `schema/entity.fbs`.
//!
//! `flatc` is not installed in the build environment, so these
//! accessors were written directly against the `flatbuffers` runtime
//! following the generated-code pattern: field voffsets are
//! `4 + 2 * declaration_index`, structs are inline, strings/vectors
//! are `ForwardsUOffset`s, and each table implements `Verifiable` so
//! untrusted buffers are fully checked before any accessor runs.
//! If flatc becomes available, regenerate and diff — the wire format
//! must stay identical.

use flatbuffers::{
    emplace_scalar, read_scalar_at, Follow, FlatBufferBuilder, ForwardsUOffset, Push,
    PushAlignment, Table, Vector, Verifiable, Verifier, WIPOffset,
};

use crate::entity::{EntityState, Quat, SaveData, Vec3, DEFAULT_HEALTH};

pub const FILE_IDENTIFIER: &str = "TKSV";

// ---- struct Vec3 / Quat: Follow + Push + Verifiable ----------------

impl<'a> Follow<'a> for Vec3 {
    type Inner = Vec3;
    #[inline]
    unsafe fn follow(buf: &'a [u8], loc: usize) -> Vec3 {
        Vec3 {
            x: read_scalar_at::<f32>(buf, loc),
            y: read_scalar_at::<f32>(buf, loc + 4),
            z: read_scalar_at::<f32>(buf, loc + 8),
        }
    }
}

impl Push for Vec3 {
    type Output = Vec3;
    #[inline]
    unsafe fn push(&self, dst: &mut [u8], _written_len: usize) {
        emplace_scalar::<f32>(&mut dst[0..], self.x);
        emplace_scalar::<f32>(&mut dst[4..], self.y);
        emplace_scalar::<f32>(&mut dst[8..], self.z);
    }
    #[inline]
    fn alignment() -> PushAlignment {
        PushAlignment::new(4)
    }
}

impl Verifiable for Vec3 {
    #[inline]
    fn run_verifier(v: &mut Verifier, pos: usize) -> Result<(), flatbuffers::InvalidFlatbuffer> {
        v.in_buffer::<Vec3>(pos)
    }
}

impl<'a> Follow<'a> for Quat {
    type Inner = Quat;
    #[inline]
    unsafe fn follow(buf: &'a [u8], loc: usize) -> Quat {
        Quat {
            x: read_scalar_at::<f32>(buf, loc),
            y: read_scalar_at::<f32>(buf, loc + 4),
            z: read_scalar_at::<f32>(buf, loc + 8),
            w: read_scalar_at::<f32>(buf, loc + 12),
        }
    }
}

impl Push for Quat {
    type Output = Quat;
    #[inline]
    unsafe fn push(&self, dst: &mut [u8], _written_len: usize) {
        emplace_scalar::<f32>(&mut dst[0..], self.x);
        emplace_scalar::<f32>(&mut dst[4..], self.y);
        emplace_scalar::<f32>(&mut dst[8..], self.z);
        emplace_scalar::<f32>(&mut dst[12..], self.w);
    }
    #[inline]
    fn alignment() -> PushAlignment {
        PushAlignment::new(4)
    }
}

impl Verifiable for Quat {
    #[inline]
    fn run_verifier(v: &mut Verifier, pos: usize) -> Result<(), flatbuffers::InvalidFlatbuffer> {
        v.in_buffer::<Quat>(pos)
    }
}

// ---- table Entity ---------------------------------------------------
// voffsets: id=4, position=6, rotation=8, health=10, name=12

#[derive(Copy, Clone)]
pub struct EntityTable<'a>(Table<'a>);

impl<'a> Follow<'a> for EntityTable<'a> {
    type Inner = EntityTable<'a>;
    #[inline]
    unsafe fn follow(buf: &'a [u8], loc: usize) -> EntityTable<'a> {
        EntityTable(Table::new(buf, loc))
    }
}

impl Verifiable for EntityTable<'_> {
    fn run_verifier(v: &mut Verifier, pos: usize) -> Result<(), flatbuffers::InvalidFlatbuffer> {
        v.visit_table(pos)?
            .visit_field::<u64>("id", 4, false)?
            .visit_field::<Vec3>("position", 6, false)?
            .visit_field::<Quat>("rotation", 8, false)?
            .visit_field::<f32>("health", 10, false)?
            .visit_field::<ForwardsUOffset<&str>>("name", 12, false)?
            .finish();
        Ok(())
    }
}

impl<'a> EntityTable<'a> {
    #[inline]
    pub fn id(&self) -> u64 {
        // Safety: buffer verified by SaveView::parse before access.
        unsafe { self.0.get::<u64>(4, Some(0)).unwrap() }
    }
    #[inline]
    pub fn position(&self) -> Vec3 {
        unsafe { self.0.get::<Vec3>(6, Some(Vec3::ZERO)).unwrap() }
    }
    #[inline]
    pub fn rotation(&self) -> Quat {
        unsafe { self.0.get::<Quat>(8, Some(Quat::IDENTITY)).unwrap() }
    }
    #[inline]
    pub fn health(&self) -> f32 {
        unsafe { self.0.get::<f32>(10, Some(DEFAULT_HEALTH)).unwrap() }
    }
    #[inline]
    pub fn name(&self) -> &'a str {
        // Empty names are omitted on encode; absent reads as "".
        unsafe { self.0.get::<ForwardsUOffset<&str>>(12, Some("")).unwrap() }
    }
}

fn build_entity<'fbb>(
    fbb: &mut FlatBufferBuilder<'fbb>,
    e: &EntityState,
) -> WIPOffset<EntityTable<'fbb>> {
    let name = if e.name.is_empty() { None } else { Some(fbb.create_string(&e.name)) };
    let start = fbb.start_table();
    // Largest alignment first, as flatc-generated code does.
    fbb.push_slot::<u64>(4, e.id, 0);
    fbb.push_slot_always::<Quat>(8, e.rotation);
    fbb.push_slot_always::<Vec3>(6, e.position);
    if let Some(name) = name {
        fbb.push_slot_always::<WIPOffset<&str>>(12, name);
    }
    fbb.push_slot::<f32>(10, e.health, DEFAULT_HEALTH);
    let table = fbb.end_table(start);
    WIPOffset::new(table.value())
}

// ---- table SaveGame -------------------------------------------------
// voffsets: version=4, tick=6, entities=8

#[derive(Copy, Clone)]
pub struct SaveTable<'a>(Table<'a>);

impl<'a> Follow<'a> for SaveTable<'a> {
    type Inner = SaveTable<'a>;
    #[inline]
    unsafe fn follow(buf: &'a [u8], loc: usize) -> SaveTable<'a> {
        SaveTable(Table::new(buf, loc))
    }
}

impl Verifiable for SaveTable<'_> {
    fn run_verifier(v: &mut Verifier, pos: usize) -> Result<(), flatbuffers::InvalidFlatbuffer> {
        v.visit_table(pos)?
            .visit_field::<u32>("version", 4, false)?
            .visit_field::<u64>("tick", 6, false)?
            .visit_field::<ForwardsUOffset<Vector<ForwardsUOffset<EntityTable>>>>(
                "entities",
                8,
                false,
            )?
            .finish();
        Ok(())
    }
}

impl<'a> SaveTable<'a> {
    #[inline]
    pub fn version(&self) -> u32 {
        unsafe { self.0.get::<u32>(4, Some(crate::CURRENT_VERSION)).unwrap() }
    }
    #[inline]
    pub fn tick(&self) -> u64 {
        unsafe { self.0.get::<u64>(6, Some(0)).unwrap() }
    }
    #[inline]
    pub fn entities(&self) -> Vector<'a, ForwardsUOffset<EntityTable<'a>>> {
        unsafe {
            self.0
                .get::<ForwardsUOffset<Vector<ForwardsUOffset<EntityTable>>>>(8, None)
                .unwrap_or_default()
        }
    }
}

/// Build a complete save buffer into `fbb` (reset first if reused)
/// and return the finished bytes borrowed from the builder.
pub fn build_save<'a>(fbb: &'a mut FlatBufferBuilder<'_>, save: &SaveData) -> &'a [u8] {
    let entity_offsets: Vec<WIPOffset<EntityTable>> =
        save.entities.iter().map(|e| build_entity(fbb, e)).collect();
    let entities = fbb.create_vector(&entity_offsets);
    let start = fbb.start_table();
    fbb.push_slot::<u64>(6, save.tick, 0);
    fbb.push_slot_always::<WIPOffset<Vector<ForwardsUOffset<EntityTable>>>>(8, entities);
    fbb.push_slot::<u32>(4, save.version, crate::CURRENT_VERSION);
    let root = fbb.end_table(start);
    let root: WIPOffset<SaveTable> = WIPOffset::new(root.value());
    fbb.finish(root, Some(FILE_IDENTIFIER));
    fbb.finished_data()
}
