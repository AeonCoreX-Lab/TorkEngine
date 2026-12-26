// TorkEngine bridge to upstream NVIDIA PhysX (pinned tag in
// build/pins.rs; physx/ source Apache-2.0, built from source
// only -- NVIDIA prebuilt binaries are under Omniverse terms
// and are never used or shipped). Original code written
// against PhysX's public headers; no upstream code is copied
// into this repository. Optional backend only, never default.

#include "tork_upstream_capi.h"

#include <PxPhysicsAPI.h>

#include <cmath>
#include <mutex>
#include <unordered_map>

TORK_UPSTREAM_DECLARE(tork_physx, TorkPhysxWorld)

namespace {

using namespace physx;

// PhysX foundation/physics are process-wide singletons; worlds
// share them under a refcount and each owns one scene.
struct Global {
    PxDefaultAllocator allocator;
    PxDefaultErrorCallback error;
    PxFoundation* foundation = nullptr;
    PxPhysics* physics = nullptr;
    PxDefaultCpuDispatcher* dispatcher = nullptr;
    int refs = 0;
};

Global& global() {
    static Global g;
    return g;
}

std::mutex& global_mutex() {
    static std::mutex m;
    return m;
}

bool acquire_global() {
    std::lock_guard<std::mutex> lock(global_mutex());
    Global& g = global();
    if (g.refs == 0) {
        g.foundation =
            PxCreateFoundation(PX_PHYSICS_VERSION, g.allocator, g.error);
        if (!g.foundation) return false;
        g.physics = PxCreatePhysics(PX_PHYSICS_VERSION, *g.foundation,
                                    PxTolerancesScale());
        if (!g.physics) return false;
        g.dispatcher = PxDefaultCpuDispatcherCreate(2);
        if (!g.dispatcher) return false;
    }
    ++g.refs;
    return true;
}

void release_global() {
    std::lock_guard<std::mutex> lock(global_mutex());
    Global& g = global();
    if (--g.refs > 0) return;
    if (g.dispatcher) g.dispatcher->release();
    if (g.physics) g.physics->release();
    if (g.foundation) g.foundation->release();
    g.dispatcher = nullptr;
    g.physics = nullptr;
    g.foundation = nullptr;
}

struct Body {
    PxRigidActor* actor = nullptr;
    PxShape* shape = nullptr;
    PxMaterial* material = nullptr;
    bool dynamic = false;
};

}  // namespace

struct TorkPhysxWorld {
    PxScene* scene = nullptr;
    std::unordered_map<std::uint64_t, Body> bodies;
    std::uint64_t next_id = 1;
};

extern "C" {

TorkPhysxWorld* tork_physx_world_create(const float gravity[3]) {
    if (!acquire_global()) return nullptr;
    Global& g = global();
    PxSceneDesc desc(g.physics->getTolerancesScale());
    desc.gravity = PxVec3(gravity[0], gravity[1], gravity[2]);
    desc.cpuDispatcher = g.dispatcher;
    desc.filterShader = PxDefaultSimulationFilterShader;
    desc.solverType = PxSolverType::eTGS;
    PxScene* scene = g.physics->createScene(desc);
    if (!scene) {
        release_global();
        return nullptr;
    }
    auto* w = new TorkPhysxWorld();
    w->scene = scene;
    return w;
}

void tork_physx_world_destroy(TorkPhysxWorld* w) {
    if (!w) return;
    for (auto& [id, body] : w->bodies) {
        w->scene->removeActor(*body.actor);
        body.actor->release();
        body.shape->release();
        body.material->release();
    }
    w->scene->release();
    delete w;
    release_global();
}

std::uint64_t tork_physx_add_body(TorkPhysxWorld* w, int shape,
                                  const float dims[3],
                                  const float position[3], int dynamic,
                                  float density, float friction,
                                  float restitution) {
    if (!w) return 0;
    Global& g = global();
    Body body;
    body.dynamic = dynamic != 0;
    body.material =
        g.physics->createMaterial(friction, friction, restitution);
    const PxTransform pose(PxVec3(position[0], position[1], position[2]));
    PxRigidActor* actor = nullptr;
    if (dynamic) {
        actor = g.physics->createRigidDynamic(pose);
    } else {
        actor = g.physics->createRigidStatic(pose);
    }
    if (!actor || !body.material) return 0;
    body.actor = actor;

    switch (shape) {
        case 0:
            body.shape = g.physics->createShape(
                PxSphereGeometry(dims[0]), *body.material, true);
            break;
        case 1:
            body.shape = g.physics->createShape(
                PxBoxGeometry(dims[0], dims[1], dims[2]), *body.material,
                true);
            break;
        case 2: {
            body.shape = g.physics->createShape(
                PxCapsuleGeometry(dims[1], dims[0]), *body.material, true);
            if (body.shape) {
                // PhysX capsules are X-axis aligned; rotate to Y.
                const float half_pi = 1.5707963267948966f;
                body.shape->setLocalPose(PxTransform(
                    PxVec3(0, 0, 0), PxQuat(half_pi, PxVec3(0, 0, 1))));
            }
            break;
        }
        default:
            actor->release();
            body.material->release();
            return 0;
    }
    if (!body.shape) {
        actor->release();
        body.material->release();
        return 0;
    }
    actor->attachShape(*body.shape);
    if (dynamic) {
        auto* dyn = static_cast<PxRigidDynamic*>(actor);
        PxRigidBodyExt::updateMassAndInertia(*dyn, density);
        dyn->setSolverIterationCounts(8, 2);
        dyn->setMaxDepenetrationVelocity(2.0f);
        dyn->setSleepThreshold(0.05f);
    }
    w->scene->addActor(*actor);
    const std::uint64_t id = w->next_id++;
    w->bodies.emplace(id, body);
    return id;
}

int tork_physx_remove_body(TorkPhysxWorld* w, std::uint64_t id) {
    if (!w) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    w->scene->removeActor(*it->second.actor);
    it->second.actor->release();
    it->second.shape->release();
    it->second.material->release();
    w->bodies.erase(it);
    return 1;
}

void tork_physx_step(TorkPhysxWorld* w, float dt) {
    if (!w || dt <= 0.0f) return;
    const float fixed = 1.0f / 240.0f;
    float remaining = dt;
    while (remaining > 0.0f) {
        const float h = remaining < fixed ? remaining : fixed;
        w->scene->simulate(h);
        w->scene->fetchResults(true);
        remaining -= h;
    }
}

int tork_physx_position(TorkPhysxWorld* w, std::uint64_t id,
                        float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    const PxVec3 p = it->second.actor->getGlobalPose().p;
    out[0] = p.x;
    out[1] = p.y;
    out[2] = p.z;
    return 1;
}

int tork_physx_velocity(TorkPhysxWorld* w, std::uint64_t id,
                        float out[3]) {
    if (!w || !out) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    if (!it->second.dynamic) {
        out[0] = out[1] = out[2] = 0.0f;
        return 1;
    }
    const PxVec3 v =
        static_cast<PxRigidDynamic*>(it->second.actor)->getLinearVelocity();
    out[0] = v.x;
    out[1] = v.y;
    out[2] = v.z;
    return 1;
}

int tork_physx_apply_impulse(TorkPhysxWorld* w, std::uint64_t id,
                             const float impulse[3]) {
    if (!w || !impulse) return 0;
    auto it = w->bodies.find(id);
    if (it == w->bodies.end()) return 0;
    if (it->second.dynamic) {
        static_cast<PxRigidDynamic*>(it->second.actor)
            ->addForce(PxVec3(impulse[0], impulse[1], impulse[2]),
                       PxForceMode::eIMPULSE, true);
    }
    return 1;
}

std::size_t tork_physx_body_count(TorkPhysxWorld* w) {
    return w ? w->bodies.size() : 0;
}

float tork_physx_raycast_down(TorkPhysxWorld* w, const float origin[3],
                              float max_distance) {
    if (!w || !origin || max_distance <= 0.0f) return -1.0f;
    PxRaycastBuffer hit;
    const bool found = w->scene->raycast(
        PxVec3(origin[0], origin[1], origin[2]), PxVec3(0, -1, 0),
        max_distance, hit);
    if (!found || !hit.hasBlock) return -1.0f;
    return hit.block.distance;
}

}  // extern "C"
