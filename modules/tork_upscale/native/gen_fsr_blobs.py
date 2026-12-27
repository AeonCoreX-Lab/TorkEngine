#!/usr/bin/env python3
"""Generate FSR 3.1 Vulkan shader-blob headers without FidelityFX_SC.

TorkEngine's own generator (no AMD tool code): it compiles the
pinned FidelityFX SDK v1.1.4 GLSL pass shaders with glslangValidator
using exactly the arguments the SDK's own CMake files specify
(sdk/src/backends/vk/CMakeShadersFSR3Upscaler.txt +
sdk/include/FidelityFX/gpu/fsr3upscaler/
CMakeCompileFSR3UpscalerShaders.txt +
sdk/include/FidelityFX/gpu/CMakeCompileShaders.txt), parses the
resulting SPIR-V for descriptor reflection (names, bindings, sets,
counts), and emits the permutation headers that the SDK's
blob accessor (sdk/src/backends/shared/blob_accessors/
ffx_fsr3upscaler_shaderblobs.cpp) includes.

Facts taken from those pinned CMake files, re-verified 2026-12-27:

* API args: glslang -e CS --target-env vulkan1.2 -S comp -Os
  -DFFX_GLSL=1
* Base args: -DFFX_GPU=1, the four *_SAMPLERS_USE_DATA_HALF options
  (0/0/1/0) and UPSAMPLE_USE_LANCZOS_TYPE=2.
* Six binary permutation options = 64 permutations per pass. Their
  order below is the order the blob accessor's
  POPULATE_PERMUTATION_KEY macro assigns the PermutationKey
  bitfields, so bit i of key.index is option i (LSB-first bitfield
  allocation, as on gcc/clang/MSVC for little-endian targets).
* Four variants per pass: base (FFX_HALF=0), _wave64 (FFX_HALF=0),
  _16bit (FFX_HALF=1), _wave64_16bit (FFX_HALF=1). For GLSL the
  wave64 variant compiles identically (CMakeCompileShaders.txt only
  adds wave args for HLSL; on Vulkan the backend forces subgroup
  size 64 at pipeline creation), so wave64 headers share the base
  blobs through the common header instead of recompiling.

Identical SPIR-V (many passes ignore most options) is deduplicated:
all unique blobs and reflection arrays live once in
ffx_fsr3upscaler_tork_blobs_common.h; each permutation header only
carries its PermutationKey type, indirection table and
PermutationInfo array.

The SDK's Vulkan backend creates pipelines with entry point
"main", while glslang is invoked with -e CS per the SDK CMake. If
glslang renames the SPIR-V entry point to CS, this generator
rewrites that one name back to "main" in the emitted blob (and
reports that it did); the shader code itself is untouched.

Usage:
  gen_fsr_blobs.py --sdk <FidelityFX-SDK checkout> --out <dir>
                   [--glslang glslangValidator] [--jobs N]
"""

import argparse
import concurrent.futures
import hashlib
import os
import struct
import subprocess
import sys
import tempfile

PASSES = [
    "autogen_reactive_pass",
    "accumulate_pass",
    "luma_pyramid_pass",
    "prepare_reactivity_pass",
    "prepare_inputs_pass",
    "shading_change_pass",
    "rcas_pass",
    "shading_change_pyramid_pass",
    "luma_instability_pass",
    "debug_view_pass",
]

# Bit order = POPULATE_PERMUTATION_KEY assignment order in the
# SDK blob accessor (see module docstring).
PERMUTATION_OPTIONS = [
    "FFX_FSR3UPSCALER_OPTION_REPROJECT_USE_LANCZOS_TYPE",
    "FFX_FSR3UPSCALER_OPTION_HDR_COLOR_INPUT",
    "FFX_FSR3UPSCALER_OPTION_LOW_RESOLUTION_MOTION_VECTORS",
    "FFX_FSR3UPSCALER_OPTION_JITTERED_MOTION_VECTORS",
    "FFX_FSR3UPSCALER_OPTION_INVERTED_DEPTH",
    "FFX_FSR3UPSCALER_OPTION_APPLY_SHARPENING",
]

BASE_DEFINES = [
    "FFX_GPU=1",
    "FFX_GLSL=1",
    "FFX_FSR3UPSCALER_OPTION_UPSAMPLE_SAMPLERS_USE_DATA_HALF=0",
    "FFX_FSR3UPSCALER_OPTION_ACCUMULATE_SAMPLERS_USE_DATA_HALF=0",
    "FFX_FSR3UPSCALER_OPTION_REPROJECT_SAMPLERS_USE_DATA_HALF=1",
    "FFX_FSR3UPSCALER_OPTION_POSTPROCESSLOCKSTATUS_SAMPLERS_USE_DATA_HALF=0",
    "FFX_FSR3UPSCALER_OPTION_UPSAMPLE_USE_LANCZOS_TYPE=2",
]

# (suffix, FFX_HALF value); wave64 shares the non-wave64 compile.
VARIANTS = [("", 0), ("_wave64", 0), ("_16bit", 1), ("_wave64_16bit", 1)]

# Reflection categories in FfxShaderBlob / POPULATE_SHADER_BLOB_FFX
# field order (ffx_types.h).
CATEGORIES = [
    ("constantBuffer", "numConstantBuffers"),
    ("srvTexture", "numSRVTextures"),
    ("uavTexture", "numUAVTextures"),
    ("srvBuffer", "numSRVBuffers"),
    ("uavBuffer", "numUAVBuffers"),
    ("sampler", "numSamplers"),
    ("rtAccelerationStructure", "numRTAccelerationStructures"),
]

# SPIR-V opcodes / enumerants used by the reflection parser
# (SPIR-V specification, Khronos).
OP_NAME = 5
OP_ENTRY_POINT = 15
OP_TYPE_IMAGE = 25
OP_TYPE_SAMPLER = 26
OP_TYPE_SAMPLED_IMAGE = 27
OP_TYPE_ARRAY = 28
OP_TYPE_RUNTIME_ARRAY = 29
OP_TYPE_STRUCT = 30
OP_TYPE_POINTER = 32
OP_CONSTANT = 43
OP_VARIABLE = 59
OP_DECORATE = 71
OP_TYPE_ACCELERATION_STRUCTURE = 5341

DECORATION_BUFFER_BLOCK = 3
DECORATION_NON_WRITABLE = 24
DECORATION_BINDING = 33
DECORATION_DESCRIPTOR_SET = 34

STORAGE_UNIFORM_CONSTANT = 0
STORAGE_UNIFORM = 2
STORAGE_STORAGE_BUFFER = 12


def spirv_words(data):
    if len(data) % 4 or len(data) < 20:
        raise ValueError("SPIR-V blob size is not a multiple of 4")
    words = list(struct.unpack("<%dI" % (len(data) // 4), data))
    if words[0] != 0x07230203:
        raise ValueError("bad SPIR-V magic 0x%08x" % words[0])
    return words


def instructions(words):
    i = 5  # skip header
    while i < len(words):
        word_count = words[i] >> 16
        opcode = words[i] & 0xFFFF
        if word_count == 0 or i + word_count > len(words):
            raise ValueError("malformed SPIR-V instruction at %d" % i)
        yield i, opcode, words[i + 1:i + word_count]
        i += word_count


def read_string(words, start):
    chars = []
    for word in words[start:]:
        for shift in (0, 8, 16, 24):
            byte = (word >> shift) & 0xFF
            if byte == 0:
                return "".join(chars), start + len(chars) // 4 + 1
            chars.append(chr(byte))
    raise ValueError("unterminated SPIR-V string")


def normalize_entry_point(words):
    """Rename a glslang -e CS entry point back to main (see docstring).

    Returns (words, renamed). Rebuilds the word stream because the
    name length changes the instruction word count.
    """
    out = list(words[:5])
    renamed = False
    for _, opcode, ops in instructions(words):
        if opcode == OP_ENTRY_POINT and len(ops) >= 3:
            name, _ = read_string(ops, 2)
            if name != "main":
                renamed = True
                name_words = []
                encoded = b"main\x00"
                encoded += b"\x00" * (-len(encoded) % 4)
                name_words = list(struct.unpack("<%dI" % (len(encoded) // 4), encoded))
                # Interface ids follow the name string.
                _, after = read_string(ops, 2)
                ops = ops[:2] + name_words + ops[after:]
        out.append(((len(ops) + 1) << 16) | opcode)
        out.extend(ops)
    return out, renamed


def reflect(words):
    """Descriptor reflection: {category: [(name, binding, count, space)]}."""
    names = {}
    decorations = {}   # id -> {decoration: [operands]}
    types = {}         # id -> (opcode, operands)
    constants = {}     # id -> int value
    variables = []     # (id, pointer_type_id, storage_class)

    for _, opcode, ops in instructions(words):
        if opcode == OP_NAME and len(ops) >= 2:
            names[ops[0]] = read_string(ops, 1)[0]
        elif opcode == OP_DECORATE and len(ops) >= 2:
            decorations.setdefault(ops[0], {})[ops[1]] = ops[2:]
        elif opcode in (OP_TYPE_IMAGE, OP_TYPE_SAMPLER, OP_TYPE_SAMPLED_IMAGE,
                        OP_TYPE_ARRAY, OP_TYPE_RUNTIME_ARRAY, OP_TYPE_STRUCT,
                        OP_TYPE_POINTER, OP_TYPE_ACCELERATION_STRUCTURE):
            types[ops[0]] = (opcode, ops[1:])
        elif opcode == OP_CONSTANT and len(ops) >= 3:
            constants[ops[1]] = ops[2]
        elif opcode == OP_VARIABLE and len(ops) >= 3:
            variables.append((ops[1], ops[0], ops[2]))

    def classify(type_id, storage, var_id):
        """(category, count) for a pointee type, unwrapping arrays."""
        opcode, ops = types[type_id]
        if opcode == OP_TYPE_ARRAY:
            category, inner = classify(ops[0], storage, var_id)
            return category, inner * constants.get(ops[1], 1)
        if opcode == OP_TYPE_RUNTIME_ARRAY:
            category, _ = classify(ops[0], storage, var_id)
            return category, 1
        if opcode == OP_TYPE_SAMPLER:
            return "sampler", 1
        if opcode == OP_TYPE_SAMPLED_IMAGE:
            return "srvTexture", 1
        if opcode == OP_TYPE_IMAGE:
            # ops: sampled_type, dim, depth, arrayed, ms, sampled, format
            return ("uavTexture" if ops[5] == 2 else "srvTexture"), 1
        if opcode == OP_TYPE_ACCELERATION_STRUCTURE:
            return "rtAccelerationStructure", 1
        if opcode == OP_TYPE_STRUCT:
            is_buffer_block = DECORATION_BUFFER_BLOCK in decorations.get(type_id, {})
            if storage == STORAGE_STORAGE_BUFFER or is_buffer_block:
                writable = DECORATION_NON_WRITABLE not in decorations.get(var_id, {})
                return ("uavBuffer" if writable else "srvBuffer"), 1
            return "constantBuffer", 1
        raise ValueError("unclassifiable descriptor type opcode %d" % opcode)

    result = {category: [] for category, _ in CATEGORIES}
    for var_id, pointer_type, storage in variables:
        deco = decorations.get(var_id, {})
        if DECORATION_BINDING not in deco:
            continue  # not a descriptor (push constant, builtin, ...)
        ptr_opcode, ptr_ops = types[pointer_type]
        if ptr_opcode != OP_TYPE_POINTER:
            raise ValueError("variable %d type is not a pointer" % var_id)
        category, count = classify(ptr_ops[1], storage, var_id)
        result[category].append((
            names.get(var_id, ""),
            deco[DECORATION_BINDING][0],
            count,
            deco.get(DECORATION_DESCRIPTOR_SET, [0])[0],
        ))
    for category in result:
        result[category].sort(key=lambda entry: (entry[3], entry[1], entry[0]))
        for name, _, _, _ in result[category]:
            if not name:
                raise ValueError("descriptor without OpName in %s" % category)
    return result


class BlobStore:
    """Deduplicated unique blobs + reflection arrays for the common header."""

    def __init__(self):
        self.blobs = []          # list of (words, reflection)
        self.by_hash = {}
        self.entry_renamed = False

    def add(self, data):
        words, renamed = normalize_entry_point(spirv_words(data))
        self.entry_renamed = self.entry_renamed or renamed
        digest = hashlib.sha256(struct.pack("<%dI" % len(words), *words)).digest()
        if digest not in self.by_hash:
            self.by_hash[digest] = len(self.blobs)
            self.blobs.append((words, reflect(words)))
        return self.by_hash[digest]


def compile_one(task):
    glslang, shader, include_dirs, defines = task
    with tempfile.TemporaryDirectory() as tmp:
        out = os.path.join(tmp, "out.spv")
        cmd = [glslang, "-e", "CS", "--target-env", "vulkan1.2",
               "-S", "comp", "-Os", "-V", shader, "-o", out]
        cmd += ["-I" + d for d in include_dirs]
        cmd += ["-D" + d for d in defines]
        proc = subprocess.run(cmd, capture_output=True, text=True)
        if proc.returncode != 0:
            raise RuntimeError("glslang failed for %s %s\n%s%s" % (
                shader, " ".join(defines), proc.stdout, proc.stderr))
        with open(out, "rb") as fh:
            return fh.read()


def c_string(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def emit_common(store, path):
    lines = [
        "// Generated by modules/tork_upscale/native/gen_fsr_blobs.py",
        "// from the pinned FidelityFX SDK v1.1.4 GLSL sources (MIT).",
        "// Do not edit; regenerate instead. Unique SPIR-V blobs and",
        "// their descriptor reflection, shared by every FSR 3.1",
        "// upscaler permutation header (identical permutations and",
        "// the GLSL wave64 variants deduplicate into this file).",
        "#pragma once",
        "#include <stdint.h>",
        "",
        "namespace tork_fsr_blobs {",
        "",
        "// Dummy arrays for empty reflection categories (count is 0,",
        "// so the backend never reads them; non-null keeps every",
        "// FfxShaderBlob field valid).",
        "static const char* tork_dummy_names[1] = {\"\"};",
        "static const uint32_t tork_dummy_values[1] = {0};",
        "",
    ]
    for index, (words, reflection) in enumerate(store.blobs):
        lines.append("static const uint32_t tork_blob_%d[%d] = {" % (index, len(words)))
        for start in range(0, len(words), 8):
            chunk = ", ".join("0x%08xu" % w for w in words[start:start + 8])
            lines.append("    " + chunk + ",")
        lines.append("};")
        for category, _ in CATEGORIES:
            entries = reflection[category]
            if not entries:
                continue
            prefix = "tork_blob_%d_%s" % (index, category)
            lines.append("static const char* %s_names[%d] = {%s};" % (
                prefix, len(entries),
                ", ".join(c_string(e[0]) for e in entries)))
            for field, pos in (("bindings", 1), ("counts", 2), ("spaces", 3)):
                lines.append("static const uint32_t %s_%s[%d] = {%s};" % (
                    prefix, field, len(entries),
                    ", ".join(str(e[pos]) for e in entries)))
        lines.append("")
    lines.append("}  // namespace tork_fsr_blobs")
    lines.append("")
    with open(path, "w") as fh:
        fh.write("\n".join(lines))


def emit_permutation_header(pass_name, suffix, blob_indices, store, path):
    name = "ffx_fsr3upscaler_%s%s" % (pass_name, suffix)
    key_type = "ffx_fsr3upscaler_%s_PermutationKey" % pass_name
    # Deduplicate within this header: indirection maps each of the
    # 64 option combinations onto a PermutationInfo entry.
    unique = []
    indirection = []
    for blob_index in blob_indices:
        if blob_index not in unique:
            unique.append(blob_index)
        indirection.append(unique.index(blob_index))

    lines = [
        "// Generated by modules/tork_upscale/native/gen_fsr_blobs.py",
        "// from the pinned FidelityFX SDK v1.1.4 GLSL sources (MIT).",
        "// Do not edit; regenerate instead.",
        "#pragma once",
        "#include <stdint.h>",
        '#include "ffx_fsr3upscaler_tork_blobs_common.h"',
        "",
        "#ifndef TORK_FSR_KEY_%s" % pass_name.upper(),
        "#define TORK_FSR_KEY_%s" % pass_name.upper(),
        "// Bit i of index is permutation option i, in the blob",
        "// accessor's POPULATE_PERMUTATION_KEY assignment order.",
        "struct %s {" % key_type,
        "    union {",
        "        struct {",
    ]
    for option in PERMUTATION_OPTIONS:
        lines.append("            uint32_t %s : 1;" % option)
    lines += [
        "        };",
        "        uint32_t index;",
        "    };",
        "};",
        "#endif  // TORK_FSR_KEY_%s" % pass_name.upper(),
        "",
        "struct %s_PermutationInfo {" % name,
        "    const uint8_t* blobData;",
        "    uint32_t blobSize;",
    ]
    for _, count_field in CATEGORIES:
        lines.append("    uint32_t %s;" % count_field)
    for category, _ in CATEGORIES:
        lines.append("    const char** %sNames;" % category)
        lines.append("    const uint32_t* %sBindings;" % category)
        lines.append("    const uint32_t* %sCounts;" % category)
        lines.append("    const uint32_t* %sSpaces;" % category)
    lines += ["};", ""]

    lines.append("static const int32_t g_%s_IndirectionTable[64] = {" % name)
    for start in range(0, 64, 16):
        lines.append("    " + ", ".join(str(v) for v in indirection[start:start + 16]) + ",")
    lines += ["};", ""]

    lines.append("static const %s_PermutationInfo g_%s_PermutationInfo[%d] = {"
                 % (name, name, len(unique)))
    for blob_index in unique:
        words, reflection = store.blobs[blob_index]
        fields = [
            "reinterpret_cast<const uint8_t*>(tork_fsr_blobs::tork_blob_%d)" % blob_index,
            "%du" % (len(words) * 4),
        ]
        fields += ["%du" % len(reflection[category]) for category, _ in CATEGORIES]
        for category, _ in CATEGORIES:
            if reflection[category]:
                prefix = "tork_fsr_blobs::tork_blob_%d_%s" % (blob_index, category)
                fields += [prefix + "_names", prefix + "_bindings",
                           prefix + "_counts", prefix + "_spaces"]
            else:
                fields += ["tork_fsr_blobs::tork_dummy_names",
                           "tork_fsr_blobs::tork_dummy_values",
                           "tork_fsr_blobs::tork_dummy_values",
                           "tork_fsr_blobs::tork_dummy_values"]
        lines.append("    {" + ", ".join(fields) + "},")
    lines += ["};", ""]
    with open(path, "w") as fh:
        fh.write("\n".join(lines))
    return len(unique)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sdk", required=True,
                        help="FidelityFX-SDK checkout (pinned v1.1.4)")
    parser.add_argument("--out", required=True, help="output header directory")
    parser.add_argument("--glslang", default="glslangValidator")
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 4)
    args = parser.parse_args()

    gpu_path = os.path.join(args.sdk, "sdk", "include", "FidelityFX", "gpu")
    shader_dir = os.path.join(
        args.sdk, "sdk", "src", "backends", "vk", "shaders", "fsr3upscaler")
    include_dirs = [gpu_path, os.path.join(gpu_path, "fsr3upscaler")]
    for pass_name in PASSES:
        shader = os.path.join(shader_dir, "ffx_fsr3upscaler_%s.glsl" % pass_name)
        if not os.path.isfile(shader):
            sys.exit("missing shader: %s" % shader)

    # Unique compiles: (pass, half, permutation). Wave64 reuses base.
    tasks = []
    task_keys = []
    for pass_name in PASSES:
        shader = os.path.join(shader_dir, "ffx_fsr3upscaler_%s.glsl" % pass_name)
        for half in (0, 1):
            for perm in range(64):
                defines = list(BASE_DEFINES) + ["FFX_HALF=%d" % half]
                defines += ["%s=%d" % (option, (perm >> bit) & 1)
                            for bit, option in enumerate(PERMUTATION_OPTIONS)]
                tasks.append((args.glslang, shader, include_dirs, defines))
                task_keys.append((pass_name, half, perm))

    print("compiling %d shader permutations with %s (jobs=%d)"
          % (len(tasks), args.glslang, args.jobs))
    store = BlobStore()
    blob_index = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for key, data in zip(task_keys, pool.map(compile_one, tasks)):
            blob_index[key] = store.add(data)
    print("unique SPIR-V blobs: %d (entry point renamed CS->main: %s)"
          % (len(store.blobs), store.entry_renamed))

    os.makedirs(args.out, exist_ok=True)
    emit_common(store, os.path.join(
        args.out, "ffx_fsr3upscaler_tork_blobs_common.h"))
    for pass_name in PASSES:
        for suffix, half in VARIANTS:
            indices = [blob_index[(pass_name, half, perm)] for perm in range(64)]
            unique = emit_permutation_header(
                pass_name, suffix, indices, store,
                os.path.join(args.out, "ffx_fsr3upscaler_%s%s_permutations.h"
                             % (pass_name, suffix)))
            print("%s%s: %d unique permutations" % (pass_name, suffix, unique))
    print("FSR_BLOBS_OK headers in %s" % args.out)


if __name__ == "__main__":
    main()
