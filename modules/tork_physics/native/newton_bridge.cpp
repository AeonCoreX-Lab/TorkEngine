// TorkEngine bridge to upstream Newton Dynamics (pinned tag
// in build/pins.rs; zlib licence). Original code written
// against Newton's public C++ headers (ndWorld / ndBodyDynamic);
// no upstream code is copied into this repository. The
// applications/, thirdParty/ and profiler trees are never
// compiled here.

#include "tork_upstream_capi.h"

#include <ndNewton.h>

#include <unordered_map>

TORK_UPSTREAM_DECLARE(tork_newton, TorkNewtonWorld)

namespace {

struct MaterialParams {
    float friction = 0.5f;
    float restitution = 0.0f;
};

// Newton resolves contact material through this callback;
// combine the two bodies' parameters (average, matching the
// other bridges' material semantics closely enough for the
// shared trait).
class ContactNotify : public ndContactNotify {
   public:
    const std::unordered_map<ndBody*, MaterialParams>* materials = nullptr;

    ndMaterial* GetMaterial(const ndContact* const contact,
                            const ndShapeInstance&,
                            const ndShapeInstance&) const override {
        MaterialParams a, b;
        if (materials) {
            auto it = materials->find(contact->GetBody0());
            if (it != materials->end()) a = it->second;
            it = materials->find(contact->GetBody1());
            if (it != materials->end()) b = it->second;
        }
        const float friction = 0.5f * (a.friction + b.friction);
        m_scratch.m_staticFriction0 = friction;
        m_scratch.m_staticFriction1 = friction;
        m_scratch.m_dynamicFriction0 = friction;
        m_scratch.m_dynamicFriction1 = friction;
        m_scratch.m_restitution =
            0.5f * (a.restitution + b.restitution);
        return &m_scratch;
    }

   private:
    mutable ndMaterial m_scratch;
};

float shape_volume(int shape, const float dims[3]) {
    const float pi = 3.14159265358979323846f;
    switch (shape) {
        case 0: return 4.0f / 3.0f * pi * dims[0] * dims[0] * dims[0];
        case 1: return 8.0f * dims[0] * dims[1] * dims[2];
        case 2: {
            const float r = dims[1];
            return pi * r * r * (2.0f * dims[0]) +
                   4.0f / 3.0f * pi * r * r * r;
        }
        default: return 1.0f;
    }
}

}  // namespace

struct TorkNewtonWorld {
    ndWorld world;
    ndVector gravity;
    std::unordered_map<std::uint64_t, ndSharedPtr<ndBody>> bodies;
    std::unordered_map<ndBody*, MaterialParams> materials;
    std::uint64_t next_id = 1;

    explicit TorkNewtonWorld(const float g[3])
        : gravity(g[0], g[1], g[2], 0.0f) {
        world.SetSubSteps(2);
        world.SetThreadCount(1);
        auto* notify = new ContactNotify();
        notify->materials = &materials;
        world.SetContactNotify(notify);
    }
};

extern "C" {

TorkNewtonWorld* tork_newton_world_create(const float gravity[3]) {
    return new TorkNewtonWorld(gravity);
}

void tork_newton_world_destroy(TorkNewtonWorld* w) {
    if (!w) return;
    for (auto& [id, body] : w->bodies) {
        w->world.RemoveBody(*body);
    }
    w->bodies.clear();
    w->world.Sync();
    delete w;
}

std::uint64_t tork_newton_add_body(TorkNewtonWorld* w, int shape,
                                   const float dims[3],
                                   const float position[3], int dynamic,
                                   float density, float friction,
                                   float restitution) {
    if (!w) return 0;
    auto make_shape = [&]() -> ndShapeInstance {
        switch (shape) {
            case 0:
                return ndShapeInstance(new ndShapeSphere(dims[0]));
            case 1:
                return ndShapeInstance(new ndShapeBox(
                    2.0f * dims[0], 2.0f * dims[1], 2.0f * dims[2]));
            case 2: {
                // Newton capsules run along local X with the
                // height parameter as half the cylinder length;
                // rotate the shape so the axis is Y.
                ndShapeInstance instance(
                    new ndShapeCapsule(dims[1], dims[1], dims[0]));
                ndMatrix local(ndVector(0.0f, 1.0f, 0.0f, 0.0f),
                               ndVector(-1.0f, 0.0f, 0.0f, 0.0f),
                               ndVector(0.0f, 0.0f, 1.0f, 0.0f),
                               ndVector(0.0f, 0.0f, 0.0f, 1.0f));
                instance.SetLocalMatrix(local);
                return instance;
            }
            default:
                return ndShapeInstance(new ndShapeSphere(0.0f));
        }
    };
    if (shape < 0 || shape > 2) return 0;
    ndShapeInstance shape_instance = make_shape();

    auto* body = new ndBodyDynamic();
    // Newton applies gravity per body through the notify
    // callback; static bodies get zero gravity and no mass.
    body->SetNotifyCallback(
        new ndBodyNotify(dynamic ? w->gravity : ndVector(0, 0, 0, 0)));
    ndMatrix matrix(ndGetIdentityMatrix());
    matrix.m_posit = ndVector(position[0], position[1], position[2], 1.0f);
    body->SetMatrix(matrix);
    body->SetCollisionShape(shape_instance);
    if (dynamic) {
        body->SetMassMatrix(density * shape_volume(shape, dims),
                            shape_instance);
    }

    ndSharedPtr<ndBody> shared(body);
    w->world.AddBody(shared);
    w->materials[body] = MaterialParams{friction, restitution};
    const std::uint64_t id = w->next_id++;
    w->bodies.emplace(id, shared);
    return id;
}

int tork_newton_remove_body(TorkNewtonWorld* w, std::uint64_t id) {
    if (!w) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    w->materials.erase(*it->second);
    w->world.RemoveBody(*it->second);
    w->bodies.erase(it);
    w->world.Sync();
    return 1;
}

void tork_newton_step(TorkNewtonWorld* w, float dt) {
    if (!w || dt <= 0.0f) return;
    const float fixed = 1.0f / 240.0f;
    float remaining = dt;
    while (remaining > 0.0f) {
        const float h = remaining < fixed ? remaining : fixed;
        w->world.Update(h);
        remaining -= h;
    }
    w->world.Sync();
}

int tork_newton_position(TorkNewtonWorld* w, std::uint64_t id,
                         float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    const ndVector p = it->second->GetMatrix().m_posit;
    out[0] = p.m_x;
    out[1] = p.m_y;
    out[2] = p.m_z;
    return 1;
}

int tork_newton_velocity(TorkNewtonWorld* w, std::uint64_t id,
                         float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    const ndVector v = it->second->GetVelocity();
    out[0] = v.m_x;
    out[1] = v.m_y;
    out[2] = v.m_z;
    return 1;
}

int tork_newton_apply_impulse(TorkNewtonWorld* w, std::uint64_t id,
                              const float impulse[3]) {
    if (!w || !impulse) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    ndBodyDynamic* body = it->second->GetAsBodyDynamic();
    if (!body) return 1;
    ndFloat32 ixx, iyy, izz, mass;
    body->GetMassMatrix(ixx, iyy, izz, mass);
    if (mass <= 0.0f) return 1;  // static body: no-op
    body->SetSleepState(false);
    const ndVector v = body->GetVelocity();
    body->SetVelocity(ndVector(v.m_x + impulse[0] / mass,
                               v.m_y + impulse[1] / mass,
                               v.m_z + impulse[2] / mass, 0.0f));
    return 1;
}

std::size_t tork_newton_body_count(TorkNewtonWorld* w) {
    return w ? w->bodies.size() : 0;
}

float tork_newton_raycast_down(TorkNewtonWorld* w, const float origin[3],
                               float max_distance) {
    if (!w || !origin || max_distance <= 0.0f) return -1.0f;
    struct Callback : ndRayCastNotify {
        ndFloat32 OnRayCastAction(const ndContactPoint&,
                                  ndFloat32 param) override {
            if (param < m_param) m_param = param;
            return param;
        }
    } callback;
    const ndVector from(origin[0], origin[1], origin[2], 1.0f);
    const ndVector to(origin[0], origin[1] - max_distance, origin[2],
                      1.0f);
    if (!w->world.RayCast(callback, from, to)) return -1.0f;
    return callback.m_param * max_distance;
}

}  // extern "C"
