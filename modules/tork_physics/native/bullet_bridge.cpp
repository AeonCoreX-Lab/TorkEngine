// TorkEngine bridge to upstream Bullet (pinned tag in
// build/pins.rs; zlib licence, Extras and examples/ThirdPartyLibs
// excluded upstream and never compiled here). Original code
// written against Bullet's public headers; no upstream code is
// copied into this repository.

#include "tork_upstream_capi.h"

#include <btBulletDynamicsCommon.h>

#include <cmath>
#include <memory>
#include <unordered_map>
#include <vector>

TORK_UPSTREAM_DECLARE(tork_bullet, TorkBulletWorld)

namespace {

struct Body {
    std::unique_ptr<btCollisionShape> shape;
    std::unique_ptr<btDefaultMotionState> motion;
    std::unique_ptr<btRigidBody> rigid;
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

struct TorkBulletWorld {
    btDefaultCollisionConfiguration config;
    btCollisionDispatcher dispatcher{&config};
    btDbvtBroadphase broadphase;
    btSequentialImpulseConstraintSolver solver;
    btDiscreteDynamicsWorld world{&dispatcher, &broadphase, &solver,
                                  &config};
    std::unordered_map<std::uint64_t, Body> bodies;
    std::uint64_t next_id = 1;
};

extern "C" {

TorkBulletWorld* tork_bullet_world_create(const float gravity[3]) {
    auto* w = new TorkBulletWorld();
    w->world.setGravity(btVector3(gravity[0], gravity[1], gravity[2]));
    return w;
}

void tork_bullet_world_destroy(TorkBulletWorld* w) {
    if (!w) return;
    for (auto& [id, body] : w->bodies) {
        w->world.removeRigidBody(body.rigid.get());
    }
    delete w;
}

std::uint64_t tork_bullet_add_body(TorkBulletWorld* w, int shape,
                                   const float dims[3],
                                   const float position[3], int dynamic,
                                   float density, float friction,
                                   float restitution) {
    if (!w) return 0;
    Body body;
    switch (shape) {
        case 0:
            body.shape = std::make_unique<btSphereShape>(dims[0]);
            break;
        case 1:
            body.shape = std::make_unique<btBoxShape>(
                btVector3(dims[0], dims[1], dims[2]));
            break;
        case 2:
            body.shape =
                std::make_unique<btCapsuleShape>(dims[1], 2.0f * dims[0]);
            break;
        default:
            return 0;
    }
    const float mass =
        dynamic ? density * shape_volume(shape, dims) : 0.0f;
    btVector3 inertia(0, 0, 0);
    if (mass > 0.0f) body.shape->calculateLocalInertia(mass, inertia);
    btTransform transform;
    transform.setIdentity();
    transform.setOrigin(btVector3(position[0], position[1], position[2]));
    body.motion = std::make_unique<btDefaultMotionState>(transform);
    btRigidBody::btRigidBodyConstructionInfo info(mass, body.motion.get(),
                                                  body.shape.get(), inertia);
    info.m_friction = friction;
    info.m_restitution = restitution;
    body.rigid = std::make_unique<btRigidBody>(info);
    w->world.addRigidBody(body.rigid.get());
    const std::uint64_t id = w->next_id++;
    w->bodies.emplace(id, std::move(body));
    return id;
}

int tork_bullet_remove_body(TorkBulletWorld* w, std::uint64_t id) {
    if (!w) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    w->world.removeRigidBody(it->second.rigid.get());
    w->bodies.erase(it);
    return 1;
}

void tork_bullet_step(TorkBulletWorld* w, float dt) {
    if (!w || dt <= 0.0f) return;
    // Fixed internal substep so large frame dt stays stable;
    // Bullet interpolates the remainder itself.
    w->world.stepSimulation(dt, 10, 1.0f / 240.0f);
}

int tork_bullet_position(TorkBulletWorld* w, std::uint64_t id,
                         float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    const btVector3& p =
        it->second.rigid->getWorldTransform().getOrigin();
    out[0] = p.x();
    out[1] = p.y();
    out[2] = p.z();
    return 1;
}

int tork_bullet_velocity(TorkBulletWorld* w, std::uint64_t id,
                         float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    const btVector3& v = it->second.rigid->getLinearVelocity();
    out[0] = v.x();
    out[1] = v.y();
    out[2] = v.z();
    return 1;
}

int tork_bullet_apply_impulse(TorkBulletWorld* w, std::uint64_t id,
                              const float impulse[3]) {
    if (!w || !impulse) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    it->second.rigid->activate(true);
    it->second.rigid->applyCentralImpulse(
        btVector3(impulse[0], impulse[1], impulse[2]));
    return 1;
}

std::size_t tork_bullet_body_count(TorkBulletWorld* w) {
    return w ? w->bodies.size() : 0;
}

float tork_bullet_raycast_down(TorkBulletWorld* w, const float origin[3],
                               float max_distance) {
    if (!w || !origin || max_distance <= 0.0f) return -1.0f;
    const btVector3 from(origin[0], origin[1], origin[2]);
    const btVector3 to(origin[0], origin[1] - max_distance, origin[2]);
    btCollisionWorld::ClosestRayResultCallback cb(from, to);
    w->world.rayTest(from, to, cb);
    if (!cb.hasHit()) return -1.0f;
    return cb.m_closestHitFraction * max_distance;
}

}  // extern "C"
