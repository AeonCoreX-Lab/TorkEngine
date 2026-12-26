//! Cap'n Proto comparison codec — **evaluation only**, behind the
//! `capnp-eval` feature. Not used by the shipped save format.
//!
//! The `capnp` compiler binary is not installed in the build
//! environment (checked 2026-12-26: no `capnp`/`flatc` on PATH), and
//! the `capnpc` build crate still needs that C++ binary, so
//! `schema/entity.capnp` cannot be compiled here. Instead this file
//! hand-writes the reader/builder types capnpc would generate, with
//! the same wire layout, against the `capnp` runtime's public
//! (doc-hidden `private`) layout API — the same API generated code
//! uses. The bytes produced are genuine Cap'n Proto messages, so the
//! size/speed bench compares real formats.
//!
//! Honest gaps vs real generated code: no reflection/introspection
//! schema (the `Introspect` impls return a placeholder and must never
//! be used for dynamic access), no RPC/pipelining types, and field
//! offsets were laid out by hand following capnpc's rules — if
//! Cap'n Proto were ever adopted, this file would be replaced by
//! actual generated code and the offsets re-verified.
//!
//! Layout (data-section element offsets; pointers numbered apart):
//! - Entity: 5 data words, 1 pointer. `id` u64@0; pos/rot/health
//!   f32@2..=9; `name` pointer 0.
//! - SaveGame: 2 data words, 1 pointer. `version` u32@0, `tick`
//!   u64@1; `entities` pointer 0.

use capnp::private::layout::{PointerBuilder, PointerReader, StructBuilder, StructReader, StructSize};
use capnp::traits::{FromPointerBuilder, FromPointerReader, SetterInput};

use crate::entity::{EntityState, Quat, SaveData, Vec3};

/// Generate the Owned/Reader/Builder trio capnpc would emit for one
/// struct, minus reflection (see module docs).
macro_rules! capnp_struct {
    ($owned:ident, $reader:ident, $builder:ident, $data:expr, $pointers:expr) => {
        pub struct $owned;

        impl capnp::introspect::Introspect for $owned {
            fn introspect() -> capnp::introspect::Type {
                // Placeholder: no compiler, so no reflection schema.
                // Encode/decode never consults this.
                capnp::introspect::TypeVariant::AnyPointer.into()
            }
        }
        impl capnp::traits::Owned for $owned {
            type Reader<'a> = $reader<'a>;
            type Builder<'a> = $builder<'a>;
        }
        impl capnp::traits::OwnedStruct for $owned {
            type Reader<'a> = $reader<'a>;
            type Builder<'a> = $builder<'a>;
        }

        #[derive(Copy, Clone)]
        pub struct $reader<'a> {
            reader: StructReader<'a>,
        }
        impl<'a> From<StructReader<'a>> for $reader<'a> {
            fn from(reader: StructReader<'a>) -> Self {
                $reader { reader }
            }
        }
        impl<'a> FromPointerReader<'a> for $reader<'a> {
            fn get_from_pointer(
                reader: &PointerReader<'a>,
                default: Option<&'a [capnp::Word]>,
            ) -> capnp::Result<Self> {
                Ok(reader.get_struct(default)?.into())
            }
        }
        impl<'a> capnp::traits::IntoInternalStructReader<'a> for $reader<'a> {
            fn into_internal_struct_reader(self) -> StructReader<'a> {
                self.reader
            }
        }
        impl SetterInput<$owned> for $reader<'_> {
            fn set_pointer_builder(
                mut pointer: PointerBuilder<'_>,
                value: Self,
                canonicalize: bool,
            ) -> capnp::Result<()> {
                pointer.set_struct(&value.reader, canonicalize)
            }
        }

        pub struct $builder<'a> {
            builder: StructBuilder<'a>,
        }
        impl capnp::traits::HasStructSize for $builder<'_> {
            const STRUCT_SIZE: StructSize = StructSize { data: $data, pointers: $pointers };
        }
        impl<'a> From<StructBuilder<'a>> for $builder<'a> {
            fn from(builder: StructBuilder<'a>) -> Self {
                $builder { builder }
            }
        }
        impl<'a> FromPointerBuilder<'a> for $builder<'a> {
            fn init_pointer(builder: PointerBuilder<'a>, _size: u32) -> Self {
                builder
                    .init_struct(<Self as capnp::traits::HasStructSize>::STRUCT_SIZE)
                    .into()
            }
            fn get_from_pointer(
                builder: PointerBuilder<'a>,
                default: Option<&'a [capnp::Word]>,
            ) -> capnp::Result<Self> {
                Ok(builder
                    .get_struct(<Self as capnp::traits::HasStructSize>::STRUCT_SIZE, default)?
                    .into())
            }
        }
        impl<'a> $builder<'a> {
            pub fn reborrow(&mut self) -> $builder<'_> {
                $builder { builder: self.builder.reborrow() }
            }
        }
    };
}

capnp_struct!(EntityOwned, EntityReader, EntityBuilder, 5, 1);
capnp_struct!(SaveOwned, SaveReader, SaveBuilder, 2, 1);

fn build_message<A: capnp::message::Allocator>(
    mut message: capnp::message::Builder<A>,
    save: &SaveData,
) -> capnp::message::Builder<A> {
    let root = message.init_root::<SaveBuilder>();
    root.builder.set_data_field::<u32>(0, save.version);
    root.builder.set_data_field::<u64>(1, save.tick);
    let mut list = capnp::struct_list::Builder::<EntityOwned>::init_pointer(
        root.builder.get_pointer_field(0),
        save.entities.len() as u32,
    );
    for (i, e) in save.entities.iter().enumerate() {
        let mut b = list.reborrow().get(i as u32);
        b.builder.set_data_field::<u64>(0, e.id);
        let floats = [
            e.position.x, e.position.y, e.position.z,
            e.rotation.x, e.rotation.y, e.rotation.z, e.rotation.w,
            e.health,
        ];
        for (j, v) in floats.iter().enumerate() {
            b.builder.set_data_field::<f32>(2 + j, *v);
        }
        if !e.name.is_empty() {
            SetterInput::<capnp::text::Owned>::set_pointer_builder(
                b.builder.reborrow().get_pointer_field(0),
                e.name.as_str(),
                false,
            )
            .expect("text set into fresh message");
        }
    }
    message
}

/// Encode as a standard Cap'n Proto message (segment table + segments).
pub fn encode_capnp(save: &SaveData) -> Vec<u8> {
    capnp::serialize::write_message_to_words(&build_message(
        capnp::message::Builder::new_default(),
        save,
    ))
}

/// Reusable-allocator encoder, mirroring `tork_serial::Encoder`, so
/// the bench does not charge Cap'n Proto fresh allocation per call
/// while FlatBuffers reuses its buffer.
pub struct CapnpEncoder {
    allocator: capnp::message::ScratchSpaceHeapAllocator<'static>,
}

impl Default for CapnpEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl CapnpEncoder {
    pub fn new() -> Self {
        // Evaluation-only: leak a 1 MiB scratch buffer so the
        // allocator can be reused across encodes without a
        // self-referential struct. One encoder per bench run.
        let scratch: &'static mut [capnp::Word] =
            Box::leak(capnp::Word::allocate_zeroed_vec(128 * 1024).into_boxed_slice());
        CapnpEncoder {
            allocator: capnp::message::ScratchSpaceHeapAllocator::new(
                capnp::Word::words_to_bytes_mut(scratch),
            ),
        }
    }

    pub fn encode(&mut self, save: &SaveData) -> Vec<u8> {
        let message = build_message(capnp::message::Builder::new(&mut self.allocator), save);
        capnp::serialize::write_message_to_words(&message)
    }
}

/// Encode with Cap'n Proto's packed encoding (zero-byte compression).
pub fn encode_capnp_packed(save: &SaveData) -> Vec<u8> {
    let message = build_message(capnp::message::Builder::new_default(), save);
    let mut out = Vec::new();
    capnp::serialize_packed::write_message(&mut out, &message).expect("write to Vec");
    out
}

fn read_root<'a>(
    bytes: &'a [u8],
) -> capnp::Result<capnp::message::Reader<capnp::serialize::BufferSegments<&'a [u8]>>> {
    let mut slice = bytes;
    capnp::serialize::read_message_from_flat_slice(
        &mut slice,
        capnp::message::ReaderOptions::default(),
    )
}

fn entity_from_reader(r: EntityReader) -> capnp::Result<EntityState> {
    let f = |j: usize| r.reader.get_data_field::<f32>(2 + j);
    let name = if r.reader.is_pointer_field_null(0) {
        String::new()
    } else {
        capnp::text::Reader::get_from_pointer(&r.reader.get_pointer_field(0), None)?
            .to_str()
            .map_err(|e| capnp::Error::failed(e.to_string()))?
            .to_string()
    };
    Ok(EntityState {
        id: r.reader.get_data_field::<u64>(0),
        position: Vec3::new(f(0), f(1), f(2)),
        rotation: Quat::new(f(3), f(4), f(5), f(6)),
        health: f(7),
        name,
    })
}

/// Decode a standard (unpacked) message into owned state.
pub fn decode_capnp(bytes: &[u8]) -> capnp::Result<SaveData> {
    let reader = read_root(bytes)?;
    let root = reader.get_root::<SaveReader>()?;
    let list = capnp::struct_list::Reader::<EntityOwned>::get_from_pointer(
        &root.reader.get_pointer_field(0),
        None,
    )?;
    let mut entities = Vec::with_capacity(list.len() as usize);
    for i in 0..list.len() {
        entities.push(entity_from_reader(list.get(i))?);
    }
    Ok(SaveData {
        version: root.reader.get_data_field::<u32>(0),
        tick: root.reader.get_data_field::<u64>(1),
        entities,
    })
}

/// Traverse without materialising owned state (bench read path):
/// returns (entity_count, checksum of ids/health/name lengths).
pub fn traverse_capnp(bytes: &[u8]) -> capnp::Result<(usize, f64)> {
    let reader = read_root(bytes)?;
    let root = reader.get_root::<SaveReader>()?;
    let list = capnp::struct_list::Reader::<EntityOwned>::get_from_pointer(
        &root.reader.get_pointer_field(0),
        None,
    )?;
    let mut checksum = root.reader.get_data_field::<u64>(1) as f64;
    for i in 0..list.len() {
        let r = list.get(i);
        checksum += r.reader.get_data_field::<u64>(0) as f64;
        checksum += r.reader.get_data_field::<f32>(9) as f64;
        if !r.reader.is_pointer_field_null(0) {
            checksum += capnp::text::Reader::get_from_pointer(
                &r.reader.get_pointer_field(0),
                None,
            )?
            .len() as f64;
        }
    }
    Ok((list.len() as usize, checksum))
}
