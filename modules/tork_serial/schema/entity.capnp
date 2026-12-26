# TorkEngine entity-state schema (Cap'n Proto) — evaluation only.
#
# The `capnp` compiler binary is not installed in the build
# environment, so this schema has never been compiled here.
# src/capnp_eval.rs hand-lays-out the same wire format capnpc would
# produce for it (see that file for offsets), purely so the bench
# compares real bytes. Position/rotation are flattened into Entity's
# data section: nested structs would each cost a pointer word plus a
# separate allocation, which is not how a performance-sensitive
# Cap'n Proto schema would be written. (FlatBuffers gets the same
# effect from inline `struct` fields.)
#
# A file ID is required by capnpc; the one below is a placeholder
# invented for this evaluation and would need to be generated
# properly (`capnp id`) before any real use.

@0x9eb32e19f86ee174;

struct Entity {
  id @0 :UInt64;
  posX @1 :Float32;
  posY @2 :Float32;
  posZ @3 :Float32;
  rotX @4 :Float32;
  rotY @5 :Float32;
  rotZ @6 :Float32;
  rotW @7 :Float32;
  health @8 :Float32 = 100.0;
  name @9 :Text;
}

struct SaveGame {
  version @0 :UInt32 = 1;
  tick @1 :UInt64;
  entities @2 :List(Entity);
}
