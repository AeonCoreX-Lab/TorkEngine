/* tork_quirrel.h — C ABI for the TorkEngine <-> Quirrel bridge.
 *
 * Declaration only: the C++ implementation against the real
 * Quirrel VM (GaijinEntertainment/quirrel, MIT — see the crate
 * README for the verified licence citation) is queued, not built
 * or linked yet. The Rust side (src/ffi.rs) mirrors these
 * declarations and returns a typed NotImplemented error while the
 * `quirrel-ffi` feature is on but the VM is not linked — there is
 * no stub implementation and no silent fallback.
 */
#ifndef TORK_QUIRREL_H
#define TORK_QUIRREL_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct tork_quirrel_vm tork_quirrel_vm;

/* Mirrors Rust SandboxLimits. Zero is invalid, not "unlimited".
 * Stack is in VM value slots; max_live_generators also caps
 * coroutine threads, which pin their frames the same way. */
typedef struct tork_quirrel_limits {
    uint64_t fuel;
    uint64_t max_time_ms;
    uint64_t max_heap_bytes;
    uint32_t max_stack_slots;
    uint32_t max_call_depth;
    uint32_t max_live_generators;
    uint64_t max_collection_entries;
} tork_quirrel_limits;

/* Diagnostic sink: raw compiler/runtime line, mapped host-side
 * (src/diagnostic.rs) into TorkEngine's uniform format. */
typedef void (*tork_quirrel_diagnostic_fn)(const char *raw_line, void *user_data);

/* Host function trampoline registered from the binding registry.
 * Arguments/results travel on the VM stack, Squirrel-family style. */
typedef int32_t (*tork_quirrel_host_fn)(void *user_data);

/* Create a VM with the manifest's stack size (value slots) and
 * cycle-collector threshold (live refcounted objects). */
tork_quirrel_vm *tork_quirrel_create(uint32_t stack_slots, uint64_t gc_threshold);
void tork_quirrel_destroy(tork_quirrel_vm *vm);

/* Register a host function by signature text
 * (e.g. "function log(string) -> null"). Returns 0 on success. */
int32_t tork_quirrel_register_function(tork_quirrel_vm *vm,
                                       const char *signature,
                                       tork_quirrel_host_fn fn,
                                       void *user_data);

/* Register a generator host function by signature text
 * (e.g. "generator function patrol(Transform) -> table").
 * The trampoline is resumed per yield; returns 0 on success. */
int32_t tork_quirrel_register_generator(tork_quirrel_vm *vm,
                                        const char *signature,
                                        tork_quirrel_host_fn fn,
                                        void *user_data);

/* Register a host class by name, optional base class name
 * (NULL for none). Fields/methods follow via the registry;
 * returns 0 on success. */
int32_t tork_quirrel_register_class(tork_quirrel_vm *vm,
                                    const char *class_name,
                                    const char *base_class_name);

/* Compile and load a script module entry file (.nut) under
 * sandbox limits. Diagnostics stream through `on_diagnostic`.
 * Returns 0 on success, non-zero on compile error. */
int32_t tork_quirrel_load_module(tork_quirrel_vm *vm,
                                 const char *entry_path,
                                 const tork_quirrel_limits *limits,
                                 tork_quirrel_diagnostic_fn on_diagnostic,
                                 void *user_data);

/* Call a loaded script function by name. Fuel/time/heap/stack
 * are enforced against the limits given at load time. */
int32_t tork_quirrel_call(tork_quirrel_vm *vm, const char *function_name);

/* Call a loaded script function and read its integer result
 * (float results truncate). Returns 0 on success. */
int32_t tork_quirrel_call_int(tork_quirrel_vm *vm,
                              const char *function_name, int64_t *out);

/* Start a script generator function by name; *out_id is the
 * handle for tork_quirrel_resume_generator*. Returns 0 on
 * success, -5 when the live-generator sandbox limit is hit. */
int32_t tork_quirrel_start_generator(tork_quirrel_vm *vm,
                                     const char *function_name,
                                     uint64_t *out_id);

/* Resume and read the yielded integer. Returns 0 while it
 * yields, 1 when it finishes, <0 on error. */
int32_t tork_quirrel_resume_generator_int(tork_quirrel_vm *vm,
                                          uint64_t generator_id,
                                          int64_t *out);

/* Last bridge/VM error text (owned by the VM, do not free). */
const char *tork_quirrel_last_error(tork_quirrel_vm *vm);

/* Resume a suspended script generator/coroutine by handle id.
 * Returns 0 while it yields, 1 when it finishes, <0 on error. */
int32_t tork_quirrel_resume_generator(tork_quirrel_vm *vm, uint64_t generator_id);

/* Run the cycle collector now (reference loops refcounting
 * cannot free). Returns the number of objects reclaimed. */
int64_t tork_quirrel_collect_garbage(tork_quirrel_vm *vm);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* TORK_QUIRREL_H */
