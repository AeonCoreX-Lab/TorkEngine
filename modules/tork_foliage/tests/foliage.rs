use tork_foliage::*;

#[test]
fn bending_pushes_away_and_falls_off() {
    let it = Interactor::new([0.0, 0.0, 0.0], 2.0, 0.5);
    let near = displacement_at([0.5, 0.0, 0.0], &it);
    let far = displacement_at([1.8, 0.0, 0.0], &it);
    let outside = displacement_at([3.0, 0.0, 0.0], &it);
    assert!(near[0] > 0.0, "pushed away from interactor");
    assert!(near[0] > far[0] && far[0] > 0.0, "falloff with distance");
    assert_eq!(outside, [0.0; 3]);
    assert!(near[2] > far[2]);
    // Opposite side pushes the opposite way.
    assert!(displacement_at([-0.5, 0.0, 0.0], &it)[0] < 0.0);
}

#[test]
fn bending_field_stamps_recovers_and_samples() {
    let mut field = BendingField::new([-5.0, -5.0], 0.5, 20, 20);
    let it = Interactor::new([0.0, 0.0, 0.0], 1.5, 0.6);
    field.update(&[it], 0.016);
    assert!(field.max_flatten() > 0.5);
    let s = field.sample([0.4, 0.0, 0.0]);
    assert!(s[2] > 0.0);
    // No interactors: bend decays toward rest.
    let before = field.max_flatten();
    for _ in 0..120 {
        field.update(&[], 1.0 / 60.0);
    }
    assert!(field.max_flatten() < before * 0.3);
}

#[test]
fn fire_spreads_and_burns_out() {
    let mut grid = FireGrid::new(24, 24, FireSettings::default(), 42);
    assert!(grid.ignite(12, 12));
    let mut peak_burning = 0;
    for _ in 0..200 {
        grid.tick();
        peak_burning = peak_burning.max(grid.burning_count());
        if grid.burning_count() == 0 {
            break;
        }
    }
    assert!(peak_burning > 5, "fire spread beyond the ignition cell");
    assert_eq!(grid.burning_count(), 0, "fire burned itself out");
    assert!(grid.burned_count() > 50, "a real area burned: {}", grid.burned_count());
}

#[test]
fn wet_and_bare_cells_do_not_burn() {
    let mut grid = FireGrid::new(10, 10, FireSettings::default(), 1);
    // Soaked ring around the centre.
    for z in 3..7 {
        for x in 3..7 {
            if !(x == 4 && z == 4) {
                grid.cell_mut(x, z).moisture = 1.0;
            }
        }
    }
    grid.cell_mut(0, 0).fuel = 0.0;
    assert!(!grid.ignite(0, 0), "bare ground cannot ignite");
    assert!(grid.ignite(4, 4));
    for _ in 0..60 {
        grid.tick();
    }
    assert_eq!(grid.burned_count(), 1, "soaked ring contained the fire");
}

#[test]
fn wind_pushes_fire_downwind() {
    let run = |wind: [f32; 2]| {
        let settings = FireSettings { wind, wind_strength: 0.9, spread_rate: 0.35, ..Default::default() };
        let mut grid = FireGrid::new(41, 41, settings, 7);
        grid.ignite(20, 20);
        for _ in 0..25 {
            grid.tick();
        }
        // Centroid x of burned+burning cells.
        let (mut sum, mut n) = (0.0f32, 0.0f32);
        for z in 0..41 {
            for x in 0..41 {
                if grid.cell(x, z).state != CellState::Unburned {
                    sum += x as f32;
                    n += 1.0;
                }
            }
        }
        sum / n.max(1.0)
    };
    let east = run([1.0, 0.0]);
    let west = run([-1.0, 0.0]);
    assert!(east > 20.5, "east wind pushed centroid east: {east}");
    assert!(west < 19.5, "west wind pushed centroid west: {west}");
}

#[test]
fn fire_is_deterministic() {
    let run = || {
        let mut grid = FireGrid::new(20, 20, FireSettings::default(), 123);
        grid.ignite(10, 10);
        for _ in 0..40 {
            grid.tick();
        }
        grid.cells.iter().map(|c| c.state as u8).collect::<Vec<_>>()
    };
    assert_eq!(run(), run());
}

#[test]
fn burned_land_regrows_and_can_burn_again() {
    let mut grid = FireGrid::new(12, 12, FireSettings::default(), 5);
    grid.ignite(6, 6);
    for _ in 0..200 {
        grid.tick();
        if grid.burning_count() == 0 {
            break;
        }
    }
    let burned = grid.burned_count();
    assert!(burned > 10);
    let settings = RegrowthSettings::default();
    let mut recovered = 0;
    for _ in 0..400 {
        recovered += regrow(&mut grid, &settings, 1.0);
    }
    assert_eq!(grid.burned_count(), 0, "all cells recovered");
    assert!(recovered >= burned);
    let avg_health: f32 = grid.cells.iter().map(|c| c.health).sum::<f32>() / grid.cells.len() as f32;
    assert!(avg_health > 0.8, "health recovered: {avg_health}");
    // Fuel is back: it can ignite again.
    assert!(grid.ignite(6, 6));
}
