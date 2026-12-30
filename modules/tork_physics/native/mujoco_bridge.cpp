// TorkEngine bridge to upstream MuJoCo (pinned tag in
// build/pins.rs; Apache-2.0, Google DeepMind). Original code
// written against MuJoCo's public C API; no upstream code is
// copied into this repository.
//
// MuJoCo models are compiled, not built body-by-body at
// runtime: an mjModel is produced from MJCF by mj_loadXML and
// its body set is fixed afterwards. This bridge therefore
// keeps the authoritative body list itself and recompiles the
// MJCF (in memory, via mjVFS) whenever a body is added or
// removed, carrying each surviving dynamic body's position,
// orientation and velocity across the recompile. Stepping,
// contacts and raycasts are MuJoCo's own (mj_step / mj_ray).
//
// Coordinate mapping: TorkEngine is Y-up; MuJoCo is usually
// Z-up but the axes are a modelling convention, so the bridge
// sets the gravity vector as given and rotates capsule geoms
// (MuJoCo capsules run along local Z) onto Y. Restitution has
// no direct MuJoCo parameter: it maps onto the contact
// solver's damping ratio (solref), 1.0 = critically damped
// (no bounce), lower = bouncier. That is an approximation,
// documented in docs/upstream-backends.md.

#include "tork_upstream_capi.h"

#include <mujoco/mujoco.h>

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <string>
#include <vector>

TORK_UPSTREAM_DECLARE(tork_mujoco, TorkMuJoCoWorld)

namespace {

struct Body {
    std::uint64_t id = 0;
    int shape = 0;
    float dims[3] = {0.0f, 0.0f, 0.0f};
    float position[3] = {0.0f, 0.0f, 0.0f};
    // Orientation (wxyz) and velocity, carried across
    // recompiles; identity / zero for a freshly added body.
    double quat[4] = {1.0, 0.0, 0.0, 0.0};
    double velocity[6] = {0.0, 0.0, 0.0, 0.0, 0.0, 0.0};
    bool dynamic = false;
    float density = 1.0f;
    float friction = 0.5f;
    float restitution = 0.0f;
};

std::string fmt(double v) {
    char buf[64];
    std::snprintf(buf, sizeof(buf), "%.9g", v);
    return buf;
}

}  // namespace

struct TorkMuJoCoWorld {
    float gravity[3] = {0.0f, -9.81f, 0.0f};
    std::vector<Body> bodies;
    std::uint64_t next_id = 1;
    mjModel* model = nullptr;
    mjData* data = nullptr;

    Body* find(std::uint64_t id) {
        for (auto& b : bodies) {
            if (b.id == id) return &b;
        }
        return nullptr;
    }
    const Body* find(std::uint64_t id) const {
        for (const auto& b : bodies) {
            if (b.id == id) return &b;
        }
        return nullptr;
    }

    int mj_body_id(std::uint64_t id) const {
        if (!model) return -1;
        const std::string name = "b" + std::to_string(id);
        return mj_name2id(model, mjOBJ_BODY, name.c_str());
    }

    // Copy live state back into the body list before a
    // recompile replaces model/data.
    void capture_state() {
        if (!model || !data) return;
        for (auto& b : bodies) {
            const int mid = mj_body_id(b.id);
            if (mid < 0) continue;
            for (int i = 0; i < 3; ++i) {
                b.position[i] =
                    static_cast<float>(data->xpos[3 * mid + i]);
            }
            for (int i = 0; i < 4; ++i) {
                b.quat[i] = data->xquat[4 * mid + i];
            }
            if (b.dynamic) {
                const int jnt = model->body_jntadr[mid];
                if (jnt >= 0) {
                    const int dof = model->jnt_dofadr[jnt];
                    for (int i = 0; i < 6; ++i) {
                        b.velocity[i] = data->qvel[dof + i];
                    }
                }
            }
        }
    }

    std::string build_mjcf() const {
        std::string xml = "<mujoco model=\"tork\">\n<option gravity=\"";
        xml += fmt(gravity[0]) + " " + fmt(gravity[1]) + " " +
               fmt(gravity[2]) + "\" timestep=\"0.002\"/>\n<worldbody>\n";
        for (const auto& b : bodies) {
            xml += "<body name=\"b" + std::to_string(b.id) +
                   "\" pos=\"" + fmt(b.position[0]) + " " +
                   fmt(b.position[1]) + " " + fmt(b.position[2]) +
                   "\">\n";
            if (b.dynamic) xml += "<freejoint/>\n";
            const double dampratio =
                std::clamp(1.0 - static_cast<double>(b.restitution),
                           0.1, 1.0);
            xml += "<geom ";
            switch (b.shape) {
                case 0:
                    xml += "type=\"sphere\" size=\"" + fmt(b.dims[0]) +
                           "\"";
                    break;
                case 1:
                    xml += "type=\"box\" size=\"" + fmt(b.dims[0]) +
                           " " + fmt(b.dims[1]) + " " + fmt(b.dims[2]) +
                           "\"";
                    break;
                default:
                    // dims = {half_height, radius}; MuJoCo capsule
                    // size is {radius, half_height} along local Z,
                    // rotated onto Y (90 degrees about X).
                    xml += "type=\"capsule\" size=\"" + fmt(b.dims[1]) +
                           " " + fmt(b.dims[0]) +
                           "\" quat=\"0.70710678 0.70710678 0 0\"";
                    break;
            }
            xml += " density=\"" + fmt(b.density) + "\" friction=\"" +
                   fmt(b.friction) + " 0.005 0.0001\" solref=\"0.02 " +
                   fmt(dampratio) + "\"/>\n</body>\n";
        }
        xml += "</worldbody>\n</mujoco>\n";
        return xml;
    }

    bool recompile() {
        capture_state();
        if (data) mj_deleteData(data);
        if (model) mj_deleteModel(model);
        data = nullptr;
        model = nullptr;
        if (bodies.empty()) return true;

        const std::string xml = build_mjcf();
        mjVFS vfs;
        mj_defaultVFS(&vfs);
        mj_addBufferVFS(&vfs, "tork.xml", xml.data(),
                        static_cast<int>(xml.size()));
        char error[1024] = "";
        model = mj_loadXML("tork.xml", &vfs, error, sizeof(error));
        mj_deleteVFS(&vfs);
        if (!model) return false;
        data = mj_makeData(model);
        if (!data) return false;

        // Restore dynamic state (position is already the body
        // pos in the MJCF; orientation/velocity go in qpos/qvel).
        for (const auto& b : bodies) {
            if (!b.dynamic) continue;
            const int mid = mj_body_id(b.id);
            if (mid < 0) continue;
            const int jnt = model->body_jntadr[mid];
            if (jnt < 0) continue;
            const int qpos = model->jnt_qposadr[jnt];
            const int dof = model->jnt_dofadr[jnt];
            for (int i = 0; i < 3; ++i) {
                data->qpos[qpos + i] = b.position[i];
            }
            for (int i = 0; i < 4; ++i) {
                data->qpos[qpos + 3 + i] = b.quat[i];
            }
            for (int i = 0; i < 6; ++i) {
                data->qvel[dof + i] = b.velocity[i];
            }
        }
        mj_forward(model, data);
        return true;
    }
};

extern "C" {

TorkMuJoCoWorld* tork_mujoco_world_create(const float gravity[3]) {
    auto* w = new TorkMuJoCoWorld();
    if (gravity) {
        w->gravity[0] = gravity[0];
        w->gravity[1] = gravity[1];
        w->gravity[2] = gravity[2];
    }
    return w;
}

void tork_mujoco_world_destroy(TorkMuJoCoWorld* w) {
    if (!w) return;
    if (w->data) mj_deleteData(w->data);
    if (w->model) mj_deleteModel(w->model);
    delete w;
}

std::uint64_t tork_mujoco_add_body(TorkMuJoCoWorld* w, int shape,
                                   const float dims[3],
                                   const float position[3], int dynamic,
                                   float density, float friction,
                                   float restitution) {
    if (!w || !dims || !position || shape < 0 || shape > 2) return 0;
    Body b;
    b.id = w->next_id++;
    b.shape = shape;
    for (int i = 0; i < 3; ++i) {
        b.dims[i] = dims[i];
        b.position[i] = position[i];
    }
    b.dynamic = dynamic != 0;
    b.density = density > 0.0f ? density : 1.0f;
    b.friction = friction;
    b.restitution = restitution;
    w->bodies.push_back(b);
    if (!w->recompile()) {
        w->bodies.pop_back();
        w->recompile();
        return 0;
    }
    return b.id;
}

int tork_mujoco_remove_body(TorkMuJoCoWorld* w, std::uint64_t id) {
    if (!w) return 0;
    const auto it = std::find_if(
        w->bodies.begin(), w->bodies.end(),
        [id](const Body& b) { return b.id == id; });
    if (it == w->bodies.end()) return 0;
    w->bodies.erase(it);
    w->recompile();
    return 1;
}

void tork_mujoco_step(TorkMuJoCoWorld* w, float dt) {
    if (!w || !w->model || !w->data || dt <= 0.0f) return;
    // Fixed substeps: MuJoCo integrates at model->opt.timestep.
    const double fixed = 1.0 / 480.0;
    double remaining = dt;
    while (remaining > 1e-9) {
        const double h = std::min(remaining, fixed);
        w->model->opt.timestep = h;
        mj_step(w->model, w->data);
        remaining -= h;
    }
}

int tork_mujoco_position(TorkMuJoCoWorld* w, std::uint64_t id,
                         float out[3]) {
    if (!w || !out) return 0;
    const Body* b = w->find(id);
    if (!b) return 0;
    const int mid = w->mj_body_id(id);
    if (mid >= 0 && w->data) {
        for (int i = 0; i < 3; ++i) {
            out[i] = static_cast<float>(w->data->xpos[3 * mid + i]);
        }
    } else {
        for (int i = 0; i < 3; ++i) out[i] = b->position[i];
    }
    return 1;
}

int tork_mujoco_velocity(TorkMuJoCoWorld* w, std::uint64_t id,
                         float out[3]) {
    if (!w || !out) return 0;
    const Body* b = w->find(id);
    if (!b) return 0;
    out[0] = out[1] = out[2] = 0.0f;
    if (!b->dynamic || !w->model || !w->data) return 1;
    const int mid = w->mj_body_id(id);
    if (mid < 0) return 1;
    const int jnt = w->model->body_jntadr[mid];
    if (jnt < 0) return 1;
    const int dof = w->model->jnt_dofadr[jnt];
    for (int i = 0; i < 3; ++i) {
        out[i] = static_cast<float>(w->data->qvel[dof + i]);
    }
    return 1;
}

int tork_mujoco_apply_impulse(TorkMuJoCoWorld* w, std::uint64_t id,
                              const float impulse[3]) {
    if (!w || !impulse) return 0;
    const Body* b = w->find(id);
    if (!b) return 0;
    if (!b->dynamic || !w->model || !w->data) return 1;
    const int mid = w->mj_body_id(id);
    if (mid < 0) return 0;
    const double mass = w->model->body_mass[mid];
    if (mass <= 0.0) return 1;
    const int jnt = w->model->body_jntadr[mid];
    if (jnt < 0) return 0;
    const int dof = w->model->jnt_dofadr[jnt];
    for (int i = 0; i < 3; ++i) {
        w->data->qvel[dof + i] += impulse[i] / mass;
    }
    return 1;
}

std::size_t tork_mujoco_body_count(TorkMuJoCoWorld* w) {
    return w ? w->bodies.size() : 0;
}

float tork_mujoco_raycast_down(TorkMuJoCoWorld* w,
                               const float origin[3],
                               float max_distance) {
    if (!w || !w->model || !w->data || !origin ||
        max_distance <= 0.0f) {
        return -1.0f;
    }
    const mjtNum pnt[3] = {origin[0], origin[1], origin[2]};
    const mjtNum vec[3] = {0.0, -1.0, 0.0};
    int geomid = -1;
    mjtNum normal[3] = {0.0, 0.0, 0.0};
    // MuJoCo 4.x mj_ray also returns the hit normal.
    const mjtNum dist = mj_ray(w->model, w->data, pnt, vec, nullptr,
                               1, -1, &geomid, normal);
    if (dist < 0.0 || dist > max_distance) return -1.0f;
    return static_cast<float>(dist);
}

}  // extern "C"
