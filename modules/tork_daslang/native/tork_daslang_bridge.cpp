// TorkEngine bridge to the upstream daslang SDK (pinned tag in
// build.rs / README; BSD-3-Clause). Original code written
// against daslang's public C++ embedding API
// (include/daScript/daScript.h, tutorials/integration/cpp);
// no upstream code is copied into this repository. daslang is
// default-enabled in the module registry (user decision
// 2026-12-26) with GDScript staying on alongside; this native
// tier still links only when the daslang-ffi feature is on.

#include "tork_daslang.h"

#include "daScript/daScript.h"

#include <array>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <mutex>
#include <sstream>
#include <string>
#include <vector>

using namespace das;

namespace {

// daslang module state is process-global: initialize once and
// never shut down while hosts may still be created (Shutdown +
// re-Initialize is not a supported host pattern upstream).
std::mutex g_init_mutex;
bool g_initialized = false;
int g_host_refs = 0;
void ensure_initialized() {
    std::lock_guard<std::mutex> lock(g_init_mutex);
    if (!g_initialized) {
        NEED_ALL_DEFAULT_MODULES;
        Module::Initialize();
        // daslib/*.das are resolved from the das root; honour
        // DAS_ROOT so hosts can point at the SDK tree instead
        // of the process working directory.
        if (const char* root = std::getenv("DAS_ROOT")) {
            setDasRoot(root);
        }
        g_initialized = true;
    }
}

// Host functions: daslang's addExtern binds a compile-time
// function pointer, so dynamic registration goes through a
// fixed set of slot trampolines bound under the registered
// names in a process-global "tork_host" module (scripts write
// `require tork_host`). 64 slots; exhaustion is an explicit
// error, never a silent drop.
struct Slot {
    tork_daslang_host_fn fn = nullptr;
    void* user_data = nullptr;
    std::string name;
};
constexpr size_t kMaxSlots = 64;
std::array<Slot, kMaxSlots> g_slots;
size_t g_slot_count = 0;
std::mutex g_slots_mutex;

template <size_t N>
int32_t slot_trampoline() {
    Slot& slot = g_slots[N];
    return slot.fn ? slot.fn(slot.user_data) : 0;
}

class Module_TorkHost : public Module {
public:
    Module_TorkHost() : Module("tork_host") {}
};

Module_TorkHost* g_host_module = nullptr;

template <size_t N>
void bind_slot(Module_TorkHost* module, ModuleLibrary& lib, const char* name) {
    addExtern<int32_t (*)(), &slot_trampoline<N>>(
        *module, lib, name, SideEffects::modifyExternal, name);
}

void bind_slot_by_index(size_t index, const char* name) {
    ModuleLibrary lib(g_host_module);
    lib.addBuiltInModule();
    switch (index) {
#define TORK_SLOT(N) \
    case N: bind_slot<N>(g_host_module, lib, name); break;
        TORK_SLOT(0) TORK_SLOT(1) TORK_SLOT(2) TORK_SLOT(3)
        TORK_SLOT(4) TORK_SLOT(5) TORK_SLOT(6) TORK_SLOT(7)
        TORK_SLOT(8) TORK_SLOT(9) TORK_SLOT(10) TORK_SLOT(11)
        TORK_SLOT(12) TORK_SLOT(13) TORK_SLOT(14) TORK_SLOT(15)
        TORK_SLOT(16) TORK_SLOT(17) TORK_SLOT(18) TORK_SLOT(19)
        TORK_SLOT(20) TORK_SLOT(21) TORK_SLOT(22) TORK_SLOT(23)
        TORK_SLOT(24) TORK_SLOT(25) TORK_SLOT(26) TORK_SLOT(27)
        TORK_SLOT(28) TORK_SLOT(29) TORK_SLOT(30) TORK_SLOT(31)
        TORK_SLOT(32) TORK_SLOT(33) TORK_SLOT(34) TORK_SLOT(35)
        TORK_SLOT(36) TORK_SLOT(37) TORK_SLOT(38) TORK_SLOT(39)
        TORK_SLOT(40) TORK_SLOT(41) TORK_SLOT(42) TORK_SLOT(43)
        TORK_SLOT(44) TORK_SLOT(45) TORK_SLOT(46) TORK_SLOT(47)
        TORK_SLOT(48) TORK_SLOT(49) TORK_SLOT(50) TORK_SLOT(51)
        TORK_SLOT(52) TORK_SLOT(53) TORK_SLOT(54) TORK_SLOT(55)
        TORK_SLOT(56) TORK_SLOT(57) TORK_SLOT(58) TORK_SLOT(59)
        TORK_SLOT(60) TORK_SLOT(61) TORK_SLOT(62) TORK_SLOT(63)
#undef TORK_SLOT
        default: break;
    }
}

// Extract `name` from "fn name(params) -> ret".
std::string signature_name(const char* signature) {
    if (!signature) return {};
    std::string s(signature);
    const size_t paren = s.find('(');
    if (paren == std::string::npos) return {};
    size_t end = paren;
    while (end > 0 && (s[end - 1] == ' ' || s[end - 1] == '\t')) --end;
    size_t begin = end;
    while (begin > 0) {
        const char c = s[begin - 1];
        const bool ident = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                           (c >= '0' && c <= '9') || c == '_';
        if (!ident) break;
        --begin;
    }
    return s.substr(begin, end - begin);
}

}  // namespace

struct tork_daslang_host {
    ModuleGroup group;
    ProgramPtr program;
    std::unique_ptr<Context> context;
    tork_daslang_limits limits{};
    bool has_limits = false;
    std::string last_error;

    void diag(tork_daslang_diagnostic_fn fn, void* user, const std::string& line) {
        if (fn) fn(line.c_str(), user);
    }
};

extern "C" {

tork_daslang_host* tork_daslang_create(void) {
    ensure_initialized();
    std::lock_guard<std::mutex> lock(g_init_mutex);
    ++g_host_refs;
    return new tork_daslang_host();
}

void tork_daslang_destroy(tork_daslang_host* host) {
    delete host;
    // Balance Initialize when the last host goes away;
    // upstream treats an unbalanced exit as fatal, and
    // Shutdown from atexit segfaults against static teardown.
    std::lock_guard<std::mutex> lock(g_init_mutex);
    if (--g_host_refs <= 0 && g_initialized) {
        Module::Shutdown();
        g_host_module = nullptr;
        g_slot_count = 0;
        g_initialized = false;
        g_host_refs = 0;
    }
}

int32_t tork_daslang_register_function(tork_daslang_host* host,
                                       const char* signature,
                                       tork_daslang_host_fn fn,
                                       void* user_data) {
    if (!host || !fn) return -1;
    const std::string name = signature_name(signature);
    if (name.empty()) return -2;
    ensure_initialized();
    std::lock_guard<std::mutex> lock(g_slots_mutex);
    for (size_t i = 0; i < g_slot_count; ++i) {
        if (g_slots[i].name == name) {
            g_slots[i].fn = fn;
            g_slots[i].user_data = user_data;
            return 0;
        }
    }
    if (g_slot_count >= kMaxSlots) return -3;
    if (!g_host_module) g_host_module = new Module_TorkHost();
    const size_t index = g_slot_count++;
    g_slots[index] = Slot{fn, user_data, name};
    bind_slot_by_index(index, name.c_str());
    return 0;
}

int32_t tork_daslang_compile(tork_daslang_host* host,
                             const char* entry_path,
                             tork_daslang_mode mode,
                             const tork_daslang_limits* limits,
                             tork_daslang_diagnostic_fn on_diagnostic,
                             void* user_data) {
    if (!host || !entry_path) return -1;
    if (mode != TORK_DASLANG_INTERPRETER) {
        // AOT/JIT pipelines are not part of this bridge; explicit
        // error, never a silent interpreter downgrade.
        host->last_error = "only interpreter mode is linked in the native bridge";
        host->diag(on_diagnostic, user_data, host->last_error);
        return -6;
    }
    if (limits) {
        host->limits = *limits;
        host->has_limits = true;
    }
    TextWriter tout;
    auto f_access = make_smart<FsFileAccess>();
    host->program = compileDaScript(entry_path, f_access, tout, host->group);
    if (!host->program || host->program->failed()) {
        if (host->program) {
            for (auto& err : host->program->errors) {
                std::string line = reportError(err.at, err.what, err.extra,
                                               err.fixme, err.cerr);
                host->last_error = line;
                host->diag(on_diagnostic, user_data, line);
            }
        }
        if (host->last_error.empty()) {
            host->last_error = std::string("compile failed: ") + entry_path;
            host->diag(on_diagnostic, user_data, host->last_error);
        }
        host->program.reset();
        return -3;
    }
    host->context = std::make_unique<Context>(host->program->getContextStackSize());
    TextWriter sim_out;
    if (!host->program->simulate(*host->context, sim_out)) {
        for (auto& err : host->program->errors) {
            std::string line = reportError(err.at, err.what, err.extra,
                                           err.fixme, err.cerr);
            host->last_error = line;
            host->diag(on_diagnostic, user_data, line);
        }
        host->context.reset();
        host->program.reset();
        return -4;
    }
    return 0;
}

int32_t tork_daslang_call(tork_daslang_host* host, const char* function_name) {
    int64_t ignored = 0;
    return tork_daslang_call_int(host, function_name, &ignored);
}

int32_t tork_daslang_call_int(tork_daslang_host* host,
                              const char* function_name, int64_t* out) {
    if (!host || !function_name || !out) return -1;
    if (!host->context) return -2;
    auto* fn = host->context->findFunction(function_name);
    if (!fn) {
        host->last_error = std::string("unknown function: ") + function_name;
        return -3;
    }
    vec4f ret = host->context->evalWithCatch(fn, nullptr);
    if (auto ex = host->context->getException()) {
        host->last_error = ex;
        return -4;
    }
    *out = static_cast<int64_t>(cast<int32_t>::to(ret));
    return 0;
}

const char* tork_daslang_last_error(tork_daslang_host* host) {
    return host ? host->last_error.c_str() : "null host";
}

}  // extern "C"
