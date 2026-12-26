// TorkEngine bridge to upstream ReactPhysics3D (pinned tag in
// build/pins.rs; zlib licence). Original code written against
// ReactPhysics3D's public headers; no upstream code is copied
// into this repository.

#include "tork_upstream_capi.h"

#include <reactphysics3d/reactphysics3d.h>

#include <unordered_map>

TORK_UPSTREAM_DECLARE(tork_reactphysics3d, TorkReactWorld)

namespace {

using namespace reactphysics3d;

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

struct TorkReactWorld {
    PhysicsCommon common;
    PhysicsWorld* world = nullptr;
    std::unordered_map<std::uint64_t, RigidBody*> bodies;
    std::uint64_t next_id = 1;
};

extern "C" {

TorkReactWorld* tork_reactphysics3d_world_create(const float gravity[3]) {
    auto* w = new TorkReactWorld();
    PhysicsWorld::WorldSettings settings;
    settings.gravity = Vector3(gravity[0], gravity[1], gravity[2]);
    settings.isSleepingEnabled = true;
    w->world = w->common.createPhysicsWorld(settings);
    return w;
}

void tork_reactphysics3d_world_destroy(TorkReactWorld* w) {
    if (!w) return;
    if (w->world) w->common.destroyPhysicsWorld(w->world);
    delete w;
}

std::uint64_t tork_reactphysics3d_add_body(
    TorkReactWorld* w, int shape, const float dims[3],
    const float position[3], int dynamic, float density, float friction,
    float restitution) {
    if (!w || !w->world) return 0;
    CollisionShape* collision_shape = nullptr;
    switch (shape) {
        case 0:
            collision_shape = w->common.createSphereShape(dims[0]);
            break;
        case 1:
            collision_shape = w->common.createBoxShape(
                Vector3(dims[0], dims[1], dims[2]));
            break;
        case 2:
            // ReactPhysics3D capsule height is the cylinder part.
            collision_shape =
                w->common.createCapsuleShape(dims[1], 2.0f * dims[0]);
            break;
        default:
            return 0;
    }
    Transform transform(Vector3(position[0], position[1], position[2]),
                        Quaternion::identity());
    RigidBody* body = w->world->createRigidBody(transform);
    body->setType(dynamic ? BodyType::DYNAMIC : BodyType::STATIC);
    if (dynamic) body->setMass(density * shape_volume(shape, dims));
    Collider* collider =
        body->addCollider(collision_shape, Transform::identity());
    Material& material = collider->getMaterial();
    material.setFrictionCoefficient(friction);
    material.setBounciness(restitution);
    const std::uint64_t id = w->next_id++;
    w->bodies.emplace(id, body);
    return id;
}

int tork_reactphysics3d_remove_body(TorkReactWorld* w, std::uint64_t id) {
    if (!w || !w->world) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    w->world->destroyRigidBody(it->second);
    w->bodies.erase(it);
    return 1;
}

void tork_reactphysics3d_step(TorkReactWorld* w, float dt) {
    if (!w || !w->world || dt <= 0.0f) return;
    // ReactPhysics3D recommends a fixed timestep; substep so a
    // large frame dt does not destabilise the solver.
    const float fixed = 1.0f / 240.0f;
    float remaining = dt;
    while (remaining > 0.0f) {
        const float h = remaining < fixed ? remaining : fixed;
        w->world->update(h);
        remaining -= h;
    }
}

int tork_reactphysics3d_position(TorkReactWorld* w, std::uint64_t id,
                                 float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    const Vector3 p = it->second->getTransform().getPosition();
    out[0] = p.x;
    out[1] = p.y;
    out[2] = p.z;
    return 1;
}

int tork_reactphysics3d_velocity(TorkReactWorld* w, std::uint64_t id,
                                 float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    const Vector3 v = it->second->getLinearVelocity();
    out[0] = v.x;
    out[1] = v.y;
    out[2] = v.z;
    return 1;
}

int tork_reactphysics3d_apply_impulse(TorkReactWorld* w, std::uint64_t id,
                                      const float impulse[3]) {
    if (!w || !impulse) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    RigidBody* body = it->second;
    const float mass = body->getMass();
    if (mass <= 0.0f) return 1;  // static body: impulse is a no-op
    body->setIsSleeping(false);
    const Vector3 v = body->getLinearVelocity();
    body->setLinearVelocity(Vector3(v.x + impulse[0] / mass,
                                    v.y + impulse[1] / mass,
                                    v.z + impulse[2] / mass));
    return 1;
}

std::size_t tork_reactphysics3d_body_count(TorkReactWorld* w) {
    return w ? w->bodies.size() : 0;
}

float tork_reactphysics3d_raycast_down(TorkReactWorld* w,
                                       const float origin[3],
                                       float max_distance) {
    if (!w || !w->world || !origin || max_distance <= 0.0f) return -1.0f;
    struct Callback : RaycastCallback {
        float closest = -1.0f;
        decimal notifyRaycastHit(const RaycastInfo& info) override {
            closest = info.hitFraction;
            return info.hitFraction;  // clip: keep only closer hits
        }
    } callback;
    Ray ray(Vector3(origin[0], origin[1], origin[2]),
            Vector3(origin[0], origin[1] - max_distance, origin[2]));
    w->world->raycast(ray, &callback);
    if (callback.closest < 0.0f) return -1.0f;
    return callback.closest * max_distance;
}

}  // extern "C"
