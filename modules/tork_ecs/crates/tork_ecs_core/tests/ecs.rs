use tork_ecs_core::{Entity, Plugin, World};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Position(f32, f32);
#[derive(Clone, Copy, Debug)]
struct Velocity(f32, f32);
#[derive(Clone, Copy, Debug)]
struct Hunger(f32);
#[derive(Clone, Debug, PartialEq)]
struct Born(u32);

#[test]
fn spawn_query_and_archetype_moves() {
    let mut world = World::new();
    let a = world.spawn(Position(0.0, 0.0));
    world.insert(a, Velocity(1.0, 2.0));
    let b = world.spawn(Position(5.0, 5.0));
    assert_eq!(world.entity_count(), 2);
    assert_eq!(world.query_entities::<Position, Velocity>(), vec![a]);
    assert_eq!(world.get::<Position>(b), Some(&Position(5.0, 5.0)));
    // Removing a component moves the entity back; values survive.
    assert!(world.remove::<Velocity>(a));
    assert!(world.query_entities::<Position, Velocity>().is_empty());
    assert_eq!(world.get::<Position>(a), Some(&Position(0.0, 0.0)));
}

#[test]
fn despawn_stale_handle_never_resolves() {
    let mut world = World::new();
    let a = world.spawn(Position(0.0, 0.0));
    assert!(world.despawn(a));
    let b = world.spawn(Position(1.0, 1.0));
    assert_ne!(a, b);
    assert!(!world.is_alive(a));
    assert!(world.is_alive(b));
    assert_eq!(world.get::<Position>(a), None);
}

#[test]
fn chunk_boundaries_and_swap_remove_locations() {
    let mut world = World::new();
    let mut entities = Vec::new();
    for i in 0..2500 {
        let e = world.spawn(Position(i as f32, 0.0));
        world.insert(e, Velocity(1.0, 0.0));
        entities.push(e);
    }
    assert_eq!(world.entity_count(), 2500);
    // Despawn scattered rows; survivors must keep correct values.
    for i in (0..2500).step_by(3) {
        assert!(world.despawn(entities[i]));
    }
    let mut seen = 0;
    world.for_each::<Position, Velocity>(|entity, pos, _vel| {
        assert_eq!(pos.0, entity.id as f32);
        seen += 1;
    });
    assert_eq!(seen, world.entity_count());
}

#[test]
fn schedule_priority_events_resources_commands() {
    let mut world = World::new();
    world.insert_resource(Hunger(7.0));
    assert_eq!(world.resource::<Hunger>().unwrap().0, 7.0);
    let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let o1 = order.clone();
    world.add_system("late", "update", 10, move |_w, _d| {
        o1.lock().unwrap().push("late");
    });
    let o2 = order.clone();
    world.add_system("early", "update", -10, move |w, _d| {
        o2.lock().unwrap().push("early");
        w.send_event(Born(42));
        w.queue_spawn(Position(9.0, 9.0));
    });
    assert_eq!(world.schedule.system_names("update"), vec!["early", "late"]);
    world.run_schedule("update", 0.1);
    assert_eq!(*order.lock().unwrap(), vec!["early", "late"]);
    assert_eq!(world.read_events::<Born>(), vec![Born(42)]);
    assert_eq!(world.entity_count(), 1); // deferred spawn applied
    world.run_schedule("update", 0.1);
    // Event from the second run only; the first rotated out.
    assert_eq!(world.read_events::<Born>(), vec![Born(42)]);
}

#[test]
fn change_detection() {
    let mut world = World::new();
    let a = world.spawn(Position(0.0, 0.0));
    world.run_schedule("update", 0.1);
    let tick = world.tick();
    world.get_mut::<Position>(a).unwrap().0 = 3.0;
    let mut changed = Vec::new();
    world.for_each_changed::<Position>(tick - 1, |e, _p| changed.push(e));
    assert_eq!(changed, vec![a]);
    let id = world.component_id::<Position>();
    assert_eq!(world.changed_since(id, tick - 1), vec![a]);
}

#[test]
fn parallel_iteration() {
    let mut world = World::new();
    for i in 0..5000 {
        let e = world.spawn(Position(i as f32, 0.0));
        world.insert(e, Velocity(1.0, 2.0));
    }
    world.par_for_each_mut::<Position, Velocity>(|_e, pos, vel| {
        pos.0 += vel.0;
        pos.1 += vel.1;
    });
    let mut total = 0.0f32;
    world.for_each::<Position, Velocity>(|_e, pos, _v| total += pos.1);
    assert_eq!(total, 10000.0);
}

struct HungerPlugin;
impl Plugin for HungerPlugin {
    fn name(&self) -> &'static str {
        "hunger"
    }
    fn build(&self, world: &mut World) {
        world.add_system("hunger", "update", 0, |w, delta| {
            w.for_each_mut::<Hunger, Position>(|_e, hunger, _p| hunger.0 += delta);
        });
    }
}

#[test]
fn plugin_builds_once() {
    let mut world = World::new();
    assert!(world.add_plugin(&HungerPlugin));
    assert!(!world.add_plugin(&HungerPlugin));
    let e = world.spawn(Position(0.0, 0.0));
    world.insert(e, Hunger(0.0));
    world.run_schedule("update", 0.5);
    assert_eq!(world.get::<Hunger>(e).unwrap().0, 0.5);
    let _ = Entity::from_handle(e.to_handle());
}


#[derive(Debug, PartialEq)]
struct Poisoned(u32);

#[test]
fn sparse_components_do_not_move_entities() {
    let mut world = World::new();
    let mut entities = Vec::new();
    for i in 0..100 {
        entities.push(world.spawn(Position(i as f32, 0.0)));
    }
    // Toggle sparse component on half; table data must stay put.
    for (i, &e) in entities.iter().enumerate() {
        if i % 2 == 0 {
            assert!(world.insert_sparse(e, Poisoned(i as u32)));
        }
    }
    for (i, &e) in entities.iter().enumerate() {
        assert_eq!(world.get::<Position>(e).unwrap().0, i as f32);
        assert_eq!(world.has_sparse::<Poisoned>(e), i % 2 == 0);
    }
    // Remove + despawn cleanup.
    assert_eq!(world.remove_sparse::<Poisoned>(entities[0]), Some(Poisoned(0)));
    assert!(world.despawn(entities[2]));
    assert!(!world.has_sparse::<Poisoned>(entities[2]));
    // Swap-remove index fixup: remaining sparse values still resolve.
    assert_eq!(world.get_sparse::<Poisoned>(entities[98]), Some(&Poisoned(98)));
}

#[test]
fn query_cache_invalidates_on_new_archetype() {
    let mut world = World::new();
    let e1 = world.spawn(Position(1.0, 0.0));
    world.insert(e1, Velocity(1.0, 0.0));
    let mut count = 0;
    world.for_each_mut::<Position, Velocity>(|_, _, _| count += 1);
    assert_eq!(count, 1);
    // New archetype with same pair via insert path.
    let e2 = world.spawn(Position(2.0, 0.0));
    world.insert(e2, Velocity(1.0, 0.0));
    let mut count = 0;
    world.for_each_mut::<Position, Velocity>(|_, _, _| count += 1);
    assert_eq!(count, 2);
    let _ = e1;
}

#[test]
fn run_conditions_gate_systems_by_state() {
    use tork_ecs_core::Access;
    #[derive(Clone, Copy, PartialEq)]
    enum GameState { Menu, Playing }
    let mut world = World::new();
    world.insert_resource(GameState::Menu);
    world.insert_resource(0u32);
    world.schedule.add_with(
        "gameplay", "update", 0, Access::new(),
        Some(Box::new(|w: &World| w.resource::<GameState>() == Some(&GameState::Playing))),
        |w, _| { *w.resource_mut::<u32>().unwrap() += 1; },
    );
    world.run_schedule("update", 0.016);
    assert_eq!(world.resource::<u32>(), Some(&0)); // gated off in Menu
    *world.resource_mut::<GameState>().unwrap() = GameState::Playing;
    world.run_schedule("update", 0.016);
    assert_eq!(world.resource::<u32>(), Some(&1));
}

#[test]
fn parallel_batches_respect_access_conflicts() {
    use tork_ecs_core::Access;
    let mut world = World::new();
    let pos = world.register::<Position>();
    let vel = world.register::<Velocity>();
    let hunger = world.register::<Hunger>();
    // movement writes Position reads Velocity; hunger writes Hunger;
    // render reads Position -> conflicts with movement only.
    world.schedule.add_with("movement", "update", 0,
        Access::new().write(pos).read(vel), None, |_, _| {});
    world.schedule.add_with("hunger", "update", 1,
        Access::new().write(hunger), None, |_, _| {});
    world.schedule.add_with("render_sync", "update", 2,
        Access::new().read(pos), None, |_, _| {});
    let batches = world.schedule.parallel_batches("update");
    assert_eq!(batches, vec![vec!["movement", "hunger"], vec!["render_sync"]]);
}

#[test]
fn hierarchy_links_cycles_and_recursive_despawn() {
    let mut world = World::new();
    let zoo = world.spawn(Position(0.0, 0.0));
    let habitat = world.spawn(Position(1.0, 0.0));
    let lion = world.spawn(Position(2.0, 0.0));
    let cub = world.spawn(Position(3.0, 0.0));
    assert!(world.hierarchy.set_parent(habitat, zoo));
    assert!(world.hierarchy.set_parent(lion, habitat));
    assert!(world.hierarchy.set_parent(cub, lion));
    // Cycle and self-link rejected.
    assert!(!world.hierarchy.set_parent(zoo, cub));
    assert!(!world.hierarchy.set_parent(zoo, zoo));
    assert_eq!(world.hierarchy.descendants(zoo).len(), 3);
    assert_eq!(world.hierarchy.parent_of(cub), Some(lion));
    // Reparent cub to habitat.
    assert!(world.hierarchy.set_parent(cub, habitat));
    assert_eq!(world.hierarchy.children_of(lion).len(), 0);
    assert_eq!(world.hierarchy.children_of(habitat).len(), 2);
    // Recursive despawn removes the whole subtree.
    assert_eq!(world.despawn_recursive(zoo), 4);
    assert_eq!(world.entity_count(), 0);
}

#[test]
fn snapshot_json_matches_editor_dock_shape() {
    let mut w = World::new();
    for i in 0..10 {
        w.spawn(Position(i as f32, 0.0));
    }
    let json = w.snapshot_json(3);
    assert!(json.contains("\"entity_count\":10"), "{json}");
    assert!(json.contains("Position\":10"), "{json}");
    assert!(json.contains("\"archetypes\":[{"), "{json}");
    // Sample capped at 3 entities.
    assert_eq!(json.matches("\"generation\"").count(), 3);
}
