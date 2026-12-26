/* tork_daslang.h — C ABI for the TorkEngine <-> daslang bridge.
 *
 * Implemented by native/tork_daslang_bridge.cpp against the real
 * daslang SDK (GaijinEntertainment/daScript, BSD-3-Clause; pin in
 * the crate README). Without the `daslang-ffi` feature nothing is
 * linked and Rust entry points return a typed FeatureDisabled
 * error — no silent fallback. Host functions are bound into a
 * process-global `tork_host` daslang module (scripts write
 * `require tork_host`) as `def name() : int`.
 */
#ifndef TORK_DASLANG_H
#define TORK_DASLANG_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct tork_daslang_host tork_daslang_host;

/* Mirrors Rust ExecutionMode. */
typedef enum tork_daslang_mode {
    TORK_DASLANG_INTERPRETER = 0,
    TORK_DASLANG_AOT = 1,
    TORK_DASLANG_JIT = 2,
    TORK_DASLANG_HYBRID = 3
} tork_daslang_mode;

/* Mirrors Rust SandboxLimits. Zero is invalid, not "unlimited". */
typedef struct tork_daslang_limits {
    uint64_t fuel;
    uint64_t max_time_ms;
    uint64_t max_memory_bytes;
    uint32_t max_call_depth;
} tork_daslang_limits;

/* Diagnostic sink: raw compiler line, mapped host-side
 * (src/diagnostic.rs) into TorkEngine's uniform format. */
typedef void (*tork_daslang_diagnostic_fn)(const char *raw_line, void *user_data);

/* Host function trampoline registered from the binding registry. */
typedef int32_t (*tork_daslang_host_fn)(void *user_data);

tork_daslang_host *tork_daslang_create(void);
void tork_daslang_destroy(tork_daslang_host *host);

/* Register a host function by name + signature text
 * (e.g. "fn spawn(entity, vec3) -> bool"). Returns 0 on success. */
int32_t tork_daslang_register_function(tork_daslang_host *host,
                                       const char *signature,
                                       tork_daslang_host_fn fn,
                                       void *user_data);

/* Compile a script module entry file under sandbox limits.
 * Diagnostics stream through `on_diagnostic`. Returns 0 on success,
 * non-zero on compile error (diagnostics already reported). */
int32_t tork_daslang_compile(tork_daslang_host *host,
                             const char *entry_path,
                             tork_daslang_mode mode,
                             const tork_daslang_limits *limits,
                             tork_daslang_diagnostic_fn on_diagnostic,
                             void *user_data);

/* Call a compiled script function by name. */
int32_t tork_daslang_call(tork_daslang_host *host, const char *function_name);

/* Call a compiled script function and read its int result. */
int32_t tork_daslang_call_int(tork_daslang_host *host,
                              const char *function_name, int64_t *out);

/* Last bridge/SDK error text (owned by the host, do not free). */
const char *tork_daslang_last_error(tork_daslang_host *host);

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* TORK_DASLANG_H */
