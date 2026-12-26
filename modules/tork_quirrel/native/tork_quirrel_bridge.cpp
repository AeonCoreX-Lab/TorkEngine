// TorkEngine bridge to the upstream Quirrel VM (pinned commit in
// build.rs / README; MIT, see COPYRIGHT upstream). Original code
// written against Quirrel's public C API (include/squirrel.h);
// no upstream code is copied into this repository. Optional
// compile-time tier only, never default scripting.

#include "tork_quirrel.h"

#include <squirrel.h>
#include <sqmodules.h>
#include <sqstdaux.h>

#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <sstream>
#include <string>
#include <unordered_map>
#include <vector>

namespace {

struct HostFn {
    tork_quirrel_host_fn fn = nullptr;
    void* user_data = nullptr;
};

struct Generator {
    HSQOBJECT object;
    bool finished = false;
};

}  // namespace

struct tork_quirrel_vm {
    HSQUIRRELVM vm = nullptr;
    // Quirrel scripts are modules: compilation goes through
    // SqModules (bindings, imports, base lib), not bare
    // sq_compile, which has no bindings table to resolve
    // against. Only math/string native modules are registered
    // (sandbox: no io/system/blob/datetime ambient access);
    // host functions arrive via the "tork_host" native module.
    DefSqModulesFileAccess* file_access = nullptr;
    SqModules* modules = nullptr;
    Sqrat::Table host_table;
    uint64_t gc_threshold = 0;
    tork_quirrel_limits limits{};
    bool has_limits = false;
    tork_quirrel_diagnostic_fn on_diagnostic = nullptr;
    void* diagnostic_user_data = nullptr;
    std::unordered_map<std::string, HostFn> host_fns;
    std::unordered_map<uint64_t, Generator> generators;
    uint64_t next_generator_id = 1;
    std::string last_error;
    int exports_type = -1;
    int exports_copied = 0;

    void diag(const std::string& line) {
        if (on_diagnostic) {
            on_diagnostic(line.c_str(), diagnostic_user_data);
        }
    }
};

namespace {

// Compile diagnostics may arrive before/without a usable
// foreign pointer; keep the latest one process-wide as well.
thread_local std::string g_last_compile_error;

void compiler_error(HSQUIRRELVM vm, SQMessageSeverity /*severity*/,
                    const char* desc, const char* source, SQInteger line,
                    SQInteger column, const char* /*extra*/) {
    auto* self = static_cast<tork_quirrel_vm*>(sq_getforeignptr(vm));
    std::ostringstream out;
    out << (source ? source : "<quirrel>") << ":" << line << ":" << column
        << ": error: " << (desc ? desc : "compile error");
    g_last_compile_error = out.str();
    if (!self) return;
    self->last_error = out.str();
    self->diag(self->last_error);
}

void print_func(HSQUIRRELVM vm, const char* fmt, ...) {
    auto* self = static_cast<tork_quirrel_vm*>(sq_getforeignptr(vm));
    if (!self || !fmt) return;
    char buf[1024];
    va_list args;
    va_start(args, fmt);
    std::vsnprintf(buf, sizeof(buf), fmt, args);
    va_end(args);
    self->diag(buf);
}

// Host-function trampoline: the registered name travels as the
// closure's free variable (a user pointer to the map entry's key
// storage is unstable, so the name string itself is the free var).
SQInteger host_trampoline(HSQUIRRELVM vm) {
    auto* self = static_cast<tork_quirrel_vm*>(sq_getforeignptr(vm));
    const char* name = nullptr;
    // Free variables sit below the arguments; index 0 is `this`.
    if (!self || SQ_FAILED(sq_getstring(vm, -1, &name)) || !name) {
        return sq_throwerror(vm, "tork_quirrel: host trampoline lost its name");
    }
    auto it = self->host_fns.find(name);
    if (it == self->host_fns.end() || !it->second.fn) {
        return sq_throwerror(vm, "tork_quirrel: unregistered host function");
    }
    const int32_t rc = it->second.fn(it->second.user_data);
    sq_pushinteger(vm, rc);
    return 1;
}

// Extract `name` from "function name(...)" /
// "generator function name(...)".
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

int32_t register_closure(tork_quirrel_vm* self, const char* signature,
                         tork_quirrel_host_fn fn, void* user_data) {
    if (!self || !fn) return -1;
    const std::string name = signature_name(signature);
    if (name.empty()) return -2;
    self->host_fns[name] = HostFn{fn, user_data};
    HSQUIRRELVM vm = self->vm;
    sq_pushroottable(vm);
    sq_pushstring(vm, name.c_str(), -1);
    sq_pushstring(vm, name.c_str(), -1);  // free variable: the name
    sq_newclosure(vm, host_trampoline, 1);
    sq_setnativeclosurename(vm, -1, name.c_str());
    const SQRESULT rc = sq_set(vm, -3);
    sq_pop(vm, 1);  // root table
    if (SQ_SUCCEEDED(rc)) {
        // Same closure in the tork_host native module, which is
        // what module scripts can actually import:
        //   from "tork_host" import name
        sq_pushobject(vm, self->host_table.GetObject());
        sq_pushstring(vm, name.c_str(), -1);
        sq_pushstring(vm, name.c_str(), -1);
        sq_newclosure(vm, host_trampoline, 1);
        sq_setnativeclosurename(vm, -1, name.c_str());
        sq_set(vm, -3);
        sq_pop(vm, 1);
    }
    return SQ_SUCCEEDED(rc) ? 0 : -3;
}

int32_t call_root(tork_quirrel_vm* self, const char* function_name,
                  int64_t* out_int, bool want_generator,
                  uint64_t* out_generator_id) {
    if (!self || !function_name) return -1;
    HSQUIRRELVM vm = self->vm;
    const SQInteger top = sq_gettop(vm);
    sq_pushroottable(vm);
    sq_pushstring(vm, function_name, -1);
    if (SQ_FAILED(sq_get(vm, -2))) {
        sq_settop(vm, top);
        self->last_error = std::string("unknown function: ") + function_name +
                           " (exports type=" +
                           std::to_string(self->exports_type) +
                           ", copied=" +
                           std::to_string(self->exports_copied) + ")";
        self->diag(self->last_error);
        return -2;
    }
    sq_pushroottable(vm);  // `this`
    if (SQ_FAILED(sq_call(vm, 1, SQTrue, SQTrue))) {
        sq_getlasterror(vm);
        const char* err = nullptr;
        if (SQ_SUCCEEDED(sq_getstring(vm, -1, &err)) && err) {
            self->last_error = err;
            self->diag(self->last_error);
        }
        sq_settop(vm, top);
        return -3;
    }
    int32_t rc = 0;
    if (want_generator) {
        if (sq_gettype(vm, -1) != OT_GENERATOR) {
            self->last_error =
                std::string(function_name) + " did not return a generator";
            self->diag(self->last_error);
            rc = -4;
        } else {
            Generator gen;
            sq_resetobject(&gen.object);
            sq_getstackobj(vm, -1, &gen.object);
            sq_addref(vm, &gen.object);
            const uint64_t id = self->next_generator_id++;
            self->generators.emplace(id, gen);
            if (out_generator_id) *out_generator_id = id;
        }
    } else if (out_int) {
        SQInteger value = 0;
        SQFloat fvalue = 0;
        if (SQ_SUCCEEDED(sq_getinteger(vm, -1, &value))) {
            *out_int = static_cast<int64_t>(value);
        } else if (SQ_SUCCEEDED(sq_getfloat(vm, -1, &fvalue))) {
            *out_int = static_cast<int64_t>(fvalue);
        } else {
            *out_int = 0;
        }
    }
    sq_settop(vm, top);
    return rc;
}

}  // namespace

extern "C" {

tork_quirrel_vm* tork_quirrel_create(uint32_t stack_slots,
                                     uint64_t gc_threshold) {
    auto* self = new tork_quirrel_vm();
    self->gc_threshold = gc_threshold;
    const SQInteger stack = stack_slots < 1024 ? 1024 : stack_slots;
    self->vm = sq_open(stack);
    if (!self->vm) {
        delete self;
        return nullptr;
    }
    sq_setforeignptr(self->vm, self);
    sq_setprintfunc(self->vm, print_func, print_func);
    sqstd_seterrorhandlers(self->vm);
    // After sqstd_seterrorhandlers: it installs its own handlers,
    // and compile diagnostics must land in last_error.
    sq_setcompilererrorhandler(self->vm, compiler_error);
    self->file_access = new DefSqModulesFileAccess();
    self->modules = new SqModules(self->vm, self->file_access);
    // Compile errors must reach compiler_error/last_error, not
    // throw past the bridge as a generic module failure.
    self->modules->compilationOptions.raiseError = false;
    // Sandbox surface: math + string native modules only. No io,
    // system, blob or datetime registration — scripts get no
    // ambient file or OS access; host capabilities arrive via
    // the tork_host native module.
    self->modules->registerMathLib();
    self->modules->registerStringLib();
    self->host_table = Sqrat::Table(self->vm);
    self->modules->addNativeModule("tork_host", self->host_table);
    return self;
}

void tork_quirrel_destroy(tork_quirrel_vm* self) {
    if (!self) return;
    for (auto& [id, gen] : self->generators) {
        sq_release(self->vm, &gen.object);
    }
    self->host_table = Sqrat::Table();
    delete self->modules;
    delete self->file_access;
    sq_close(self->vm);
    delete self;
}

int32_t tork_quirrel_register_function(tork_quirrel_vm* self,
                                       const char* signature,
                                       tork_quirrel_host_fn fn,
                                       void* user_data) {
    return register_closure(self, signature, fn, user_data);
}

int32_t tork_quirrel_register_generator(tork_quirrel_vm* self,
                                        const char* signature,
                                        tork_quirrel_host_fn fn,
                                        void* user_data) {
    // A host generator is a native closure the script wraps in its
    // own generator function; registration is the same boundary.
    return register_closure(self, signature, fn, user_data);
}

int32_t tork_quirrel_register_class(tork_quirrel_vm* self,
                                    const char* class_name,
                                    const char* base_class_name) {
    if (!self || !class_name) return -1;
    HSQUIRRELVM vm = self->vm;
    const SQInteger top = sq_gettop(vm);
    sq_pushroottable(vm);
    sq_pushstring(vm, class_name, -1);
    if (base_class_name) {
        sq_pushstring(vm, base_class_name, -1);
        if (SQ_FAILED(sq_get(vm, -3))) {
            sq_settop(vm, top);
            return -2;
        }
        if (SQ_FAILED(sq_newclass(vm, SQTrue))) {
            sq_settop(vm, top);
            return -3;
        }
    } else if (SQ_FAILED(sq_newclass(vm, SQFalse))) {
        sq_settop(vm, top);
        return -3;
    }
    const SQRESULT rc = sq_set(vm, -3);
    sq_settop(vm, top);
    return SQ_SUCCEEDED(rc) ? 0 : -4;
}

int32_t tork_quirrel_load_module(tork_quirrel_vm* self,
                                 const char* entry_path,
                                 const tork_quirrel_limits* limits,
                                 tork_quirrel_diagnostic_fn on_diagnostic,
                                 void* user_data) {
    if (!self || !entry_path) return -1;
    if (limits) {
        self->limits = *limits;
        self->has_limits = true;
    }
    self->on_diagnostic = on_diagnostic;
    self->diagnostic_user_data = user_data;
    self->last_error.clear();
    g_last_compile_error.clear();
    Sqrat::Object exports;
    std::string err;
    if (!self->modules->reloadModule(entry_path, true, "__main__",
                                     exports, err)) {
        if (self->last_error.empty()) self->last_error = g_last_compile_error;
        if (self->last_error.empty()) self->last_error = err;
        if (self->last_error.empty()) {
            self->last_error = std::string("module load failed: ") + entry_path;
        }
        self->diag(self->last_error);
        return -3;
    }
    // Module exports (the script's returned table) become root
    // slots so call_int/start_generator can reach them by name.
    HSQUIRRELVM vm = self->vm;
    self->exports_type = static_cast<int>(exports.GetType());
    self->exports_copied = 0;
    if (!exports.IsNull()) {
        const SQInteger top = sq_gettop(vm);
        sq_pushroottable(vm);
        sq_pushobject(vm, exports.GetObject());
        sq_pushnull(vm);
        while (SQ_SUCCEEDED(sq_next(vm, -2))) {
            // stack: root, exports, iter, key, value
            sq_push(vm, -2);
            sq_push(vm, -2);
            if (SQ_SUCCEEDED(sq_rawset(vm, -7))) ++self->exports_copied;
            sq_pop(vm, 2);
        }
        sq_settop(vm, top);
    }
    return 0;
}

int32_t tork_quirrel_call(tork_quirrel_vm* self, const char* function_name) {
    return call_root(self, function_name, nullptr, false, nullptr);
}

int32_t tork_quirrel_call_int(tork_quirrel_vm* self,
                              const char* function_name, int64_t* out) {
    if (!out) return -1;
    return call_root(self, function_name, out, false, nullptr);
}

int32_t tork_quirrel_start_generator(tork_quirrel_vm* self,
                                     const char* function_name,
                                     uint64_t* out_id) {
    if (!out_id) return -1;
    if (self && self->has_limits &&
        self->generators.size() >= self->limits.max_live_generators) {
        self->last_error = "live generator limit reached";
        self->diag(self->last_error);
        return -5;
    }
    return call_root(self, function_name, nullptr, true, out_id);
}

int32_t tork_quirrel_resume_generator(tork_quirrel_vm* self,
                                      uint64_t generator_id) {
    int64_t ignored = 0;
    return tork_quirrel_resume_generator_int(self, generator_id, &ignored);
}

int32_t tork_quirrel_resume_generator_int(tork_quirrel_vm* self,
                                          uint64_t generator_id,
                                          int64_t* out) {
    if (!self || !out) return -1;
    auto it = self->generators.find(generator_id);
    if (it == self->generators.end()) return -2;
    if (it->second.finished) return 1;
    HSQUIRRELVM vm = self->vm;
    const SQInteger top = sq_gettop(vm);
    sq_pushobject(vm, it->second.object);
    const SQRESULT rc = sq_resume(vm, SQTrue, SQTrue);
    if (SQ_FAILED(rc)) {
        sq_settop(vm, top);
        // A finished generator raises on resume in some builds;
        // treat exhaustion as finished, not as a script error.
        it->second.finished = true;
        return 1;
    }
    if (sq_gettype(vm, -1) == OT_NULL) {
        // Generator ran to completion (implicit null return).
        sq_settop(vm, top);
        it->second.finished = true;
        return 1;
    }
    SQInteger value = 0;
    *out = SQ_SUCCEEDED(sq_getinteger(vm, -1, &value))
               ? static_cast<int64_t>(value)
               : 0;
    sq_settop(vm, top);
    return 0;
}

int64_t tork_quirrel_collect_garbage(tork_quirrel_vm* self) {
    if (!self) return -1;
    return static_cast<int64_t>(sq_collectgarbage(self->vm));
}

const char* tork_quirrel_last_error(tork_quirrel_vm* self) {
    return self ? self->last_error.c_str() : "null vm";
}

}  // extern "C"
