/* tork_bridge.h — C ABI for the TorkEngine FFI batch bridge.
 *
 * One crossing per system batch, not per entity: queue whole batches
 * (transforms, spawns, despawns, audio events) into preallocated
 * arenas, then tork_bridge_submit() hands the backend the entire
 * frame in a single callback.
 *
 * Layout contract (must match src/ffi.rs and src/command.rs):
 *  - Handles are packed uint64_t: (generation << 32) | index.
 *    0 is never a valid handle.
 *  - Transform floats are stride 10: px py pz qx qy qz qw sx sy sz.
 *  - Pointers in TorkBatchView are valid only during the callback.
 *  - A bridge is single-threaded: fill, submit, reuse.
 */
#ifndef TORK_BRIDGE_H
#define TORK_BRIDGE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct TorkBridge TorkBridge;

/* Status codes. */
enum {
    TORK_BRIDGE_OK = 0,
    TORK_BRIDGE_ERR_NULL = 1,
    TORK_BRIDGE_ERR_LENGTH = 2,
    TORK_BRIDGE_ERR_CAPACITY = 3,
    TORK_BRIDGE_ERR_INVALID_HANDLE = 4,
    TORK_BRIDGE_ERR_PANIC = 5
};

/* Command kinds (TorkCommandHeader.kind). Never renumber. */
enum {
    TORK_COMMAND_TRANSFORM_BATCH = 0,
    TORK_COMMAND_SPAWN_BATCH = 1,
    TORK_COMMAND_DESPAWN_BATCH = 2,
    TORK_COMMAND_AUDIO_EVENT_BATCH = 3,
    TORK_COMMAND_BUFFER_UPLOAD_BATCH = 4 /* appended, never renumber */
};

typedef struct {
    uint32_t index;
    uint32_t generation;
} TorkHandle;

typedef struct {
    uint32_t kind;
    uint32_t offset; /* element offset into that kind's arena */
    uint32_t count;  /* entities/events in this batch */
} TorkCommandHeader;

typedef struct {
    TorkHandle source; /* invalid handle = non-spatial/UI sound */
    uint32_t clip_id;
    uint32_t flags;    /* caller-defined, transported uninterpreted */
    float volume;
    float pitch;
    float position[3];
} TorkAudioEvent;

typedef struct {
    uint32_t buffer_id;  /* caller-assigned GPU buffer identity */
    uint32_t dst_offset; /* byte offset in the GPU buffer */
    uint32_t src_offset; /* byte offset in the upload byte arena */
    uint32_t len;        /* payload bytes */
} TorkBufferUpload;

typedef struct {
    uint64_t frame;
    const TorkCommandHeader *commands;
    uint32_t command_count;
    const TorkHandle *transform_handles;
    const float *transform_floats; /* transform_count * 10 floats */
    uint32_t transform_count;
    const TorkHandle *spawn_handles;
    const uint32_t *spawn_archetypes;
    const float *spawn_floats;     /* spawn_count * 10 floats */
    uint32_t spawn_count;
    const TorkHandle *despawn_handles;
    uint32_t despawn_count;
    const TorkAudioEvent *audio_events;
    uint32_t audio_event_count;
    const TorkBufferUpload *uploads; /* appended fields */
    uint32_t upload_count;
    const uint8_t *upload_bytes;     /* src_offset indexes here */
    uint32_t upload_byte_count;
} TorkBatchView;

typedef struct {
    uint64_t frame;
    uint32_t commands;
    uint32_t transforms;
    uint32_t spawns;
    uint32_t despawns;
    uint32_t audio_events;
    uint32_t uploads;      /* appended fields */
    uint32_t upload_bytes;
} TorkFrameSummary;

typedef void (*TorkSubmitCallback)(const TorkBatchView *view, void *user_data);

/* Capacities are entities/events per batch kind, preallocated once;
 * pushes beyond them fail with TORK_BRIDGE_ERR_CAPACITY instead of
 * allocating mid-frame. */
TorkBridge *tork_bridge_create(uint32_t transform_capacity,
                               uint32_t spawn_capacity,
                               uint32_t despawn_capacity,
                               uint32_t audio_capacity,
                               uint32_t command_capacity);
/* Same, with explicit buffer-upload arena capacities. */
TorkBridge *tork_bridge_create_ex(uint32_t transform_capacity,
                                  uint32_t spawn_capacity,
                                  uint32_t despawn_capacity,
                                  uint32_t audio_capacity,
                                  uint32_t command_capacity,
                                  uint32_t upload_capacity,
                                  uint32_t upload_byte_capacity);
void tork_bridge_destroy(TorkBridge *bridge);

/* Generational handles, packed. alloc returns 0 on a null bridge. */
uint64_t tork_bridge_alloc_handle(TorkBridge *bridge);
int32_t tork_bridge_free_handle(TorkBridge *bridge, uint64_t handle_bits);
int32_t tork_bridge_handle_is_alive(TorkBridge *bridge, uint64_t handle_bits);

/* Queue whole batches. Arrays are copied; caller keeps ownership. */
int32_t tork_bridge_push_transforms(TorkBridge *bridge,
                                    const uint64_t *handles,
                                    const float *floats, uint32_t count);
int32_t tork_bridge_push_spawns(TorkBridge *bridge,
                                const uint64_t *handles,
                                const uint32_t *archetypes,
                                const float *floats, uint32_t count);
int32_t tork_bridge_push_despawns(TorkBridge *bridge,
                                  const uint64_t *handles, uint32_t count);
int32_t tork_bridge_push_audio(TorkBridge *bridge,
                               const TorkAudioEvent *events, uint32_t count);
/* Buffer-upload batch: records' src_offset indexes into bytes. */
int32_t tork_bridge_push_uploads(TorkBridge *bridge,
                                 const TorkBufferUpload *records,
                                 uint32_t record_count,
                                 const uint8_t *bytes, uint32_t byte_count);

/* One crossing: callback receives the whole frame, then the buffer
 * is cleared for reuse (allocations kept). Null callback = discard. */
int32_t tork_bridge_submit(TorkBridge *bridge, TorkSubmitCallback callback,
                           void *user_data);
int32_t tork_bridge_clear(TorkBridge *bridge);
uint32_t tork_bridge_command_count(TorkBridge *bridge);
int32_t tork_bridge_last_frame(TorkBridge *bridge, TorkFrameSummary *out);

#ifdef __cplusplus
}
#endif

#endif /* TORK_BRIDGE_H */
