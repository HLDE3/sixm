use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};
use larp_mod_api::{Args, Guid, Mod, Vector3, game, natives as n, script::{camera, entity}};
use crate::sky_cam::{self, Shot};
use crate::outfit::{self, Dressed, Look};

static ACTORS: Mutex<Vec<(u64, Guid)>> = Mutex::new(Vec::new());

pub(crate) fn owns_actor(ped: Guid, model: u64) -> bool {
    ACTORS.lock().unwrap_or_else(|e| e.into_inner()).contains(&(model, ped))
}

#[derive(Default)]
pub(crate) struct Selection {
    camera: Option<Camera>,
    body: Option<(Guid, bool, bool)>,
    looks: HashMap<Guid, Dressed>,
}
struct Camera {
    id: i32,
    start: Shot,
    target: Shot,
    changed: Instant,
    checked: Instant,
}

fn view_towards(eye: [f32; 3], target: [f32; 3]) -> Option<Shot> {
    let [x, y, z] = std::array::from_fn(|i| target[i] - eye[i]);
    let horizontal = x.hypot(y);
    (horizontal > 0.1).then(|| Shot {
        pos: eye, pitch: z.atan2(horizontal), heading: (-x).atan2(y),
    })
}

pub(crate) fn projected_actor(m: &Mod, model: u64, ped: Guid) -> Option<[f32; 6]> {
    let (lo, hi) = crate::ride::bounds(m, model)?;
    let project = |offset| {
        let at = entity::get_offset_from_entity_in_world_coords(m, ped, offset)?;
        crate::nameplates::on_screen(m, at)
    };
    let inset_y = (lo[1] + hi[1]) * 0.5;
    let mut points = Vec::with_capacity(8);
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                if let Some(point) = project(Vector3::new(x, y, z)) {
                    points.push(point);
                }
            }
        }
    }
    let [left, top, right, bottom] = screen_rect(&points)?;
    let (marker_x, marker_y) = project(Vector3::new((lo[0] + hi[0]) * 0.5, inset_y, hi[2] + 0.14))
        .unwrap_or(((left + right) * 0.5, top - 0.035));
    Some([(left + right) * 0.5, (top + bottom) * 0.5, right - left, bottom - top, marker_x, marker_y.max(0.)])
}

fn screen_rect(points: &[(f32, f32)]) -> Option<[f32; 4]> {
    let &(x, y) = points.first()?;
    let rect = points.iter().fold([x, y, x, y], |[left, top, right, bottom], &(x, y)| {
        [left.min(x), top.min(y), right.max(x), bottom.max(y)]
    });
    (rect[2] > rect[0] && rect[3] > rect[1]).then_some(rect)
}

impl Selection {
    pub(crate) fn update_actors(&mut self, actors: &[Option<(u64, Guid)>]) {
        let next: Vec<_> = actors.iter().flatten().copied().collect();
        {
            let mut active = ACTORS.lock().unwrap_or_else(|e| e.into_inner());
            if *active == next { return; }
            *active = next;
        }
        self.looks.retain(|ped, _| {
            let keep = actors.iter().flatten().any(|&(_, actor)| actor == *ped);
            if !keep { outfit::cancel_ped(*ped); }
            keep
        });
    }

    pub(crate) fn dress(&mut self, m: &Mod, model: u64, ped: Guid, look: &Look) -> bool {
        owns_actor(ped, model)
            && outfit::dress_preview(m, self.looks.entry(ped).or_default(), ped, model, look)
    }

    pub(crate) fn aim(&mut self, m: &Mod, eye: [f32; 3], at: [f32; 3]) -> bool {
        if !eye.iter().chain(&at).all(|v| v.is_finite() && v.abs() < 100_000.0) { return false; }
        let Some(target) = view_towards(eye, at) else { return false };
        if let Some(camera) = &mut self.camera {
            camera.start = sky_cam::view(m).unwrap_or(camera.target);
            camera.target = target;
            camera.changed = Instant::now();
            return true;
        }
        sky_cam::stop(m);
        crate::killer_cam::stop(m);
        let Some(id) = sky_cam::with_ready(|| camera::create_camera(m, crate::script_markers::joaat("DEFAULT_SCRIPTED_CAMERA") as i32, true)).flatten()
            .filter(|&id| id > 0) else { return false };
        sky_cam::with_ready(|| {
            let _ = camera::set_cam_fov(m, id, 42.);
            let _ = camera::set_cam_active(m, id, true);
            let _ = camera::render_script_cams(m, true, false, 0, true, false, 0);
        });
        sky_cam::apply(m, id, target);
        let now = Instant::now();
        self.camera = Some(Camera { id, start: target, target, changed: now, checked: now });
        self.keep_body(m);
        true
    }

    fn keep_body(&mut self, m: &Mod) {
        let Some(ped) = game::player_ped(m) else { return };
        if self.body.is_some_and(|(previous, _, _)| previous == ped) {
            if entity::is_entity_visible(m, ped) == Some(true) {
                let _ = m.call(n::SET_ENTITY_VISIBLE, &Args::new().guid(ped).bool(false).bool(false));
            }
            if entity::is_entity_frozen(m, ped) == Some(false) {
                let _ = m.call(n::FREEZE_ENTITY_POSITION, &Args::new().guid(ped).bool(true));
            }
            return;
        }
        self.restore_body(m);
        let (Some(visible), Some(frozen)) = (entity::is_entity_visible(m, ped), entity::is_entity_frozen(m, ped)) else { return };
        self.body = Some((ped, visible, frozen));
        let _ = m.call(n::SET_ENTITY_VISIBLE, &Args::new().guid(ped).bool(false).bool(false));
        let _ = m.call(n::FREEZE_ENTITY_POSITION, &Args::new().guid(ped).bool(true));
    }

    fn restore_body(&mut self, m: &Mod) {
        if let Some((ped, visible, frozen)) = self.body.take()
            && crate::world::existence(m, ped) == Some(true)
        {
            let _ = m.call(n::SET_ENTITY_VISIBLE, &Args::new().guid(ped).bool(visible).bool(false));
            let _ = m.call(n::FREEZE_ENTITY_POSITION, &Args::new().guid(ped).bool(frozen));
        }
    }

    pub(crate) fn tick(&mut self, m: &Mod) {
        let Some(camera) = &mut self.camera else { return };
        let t = sky_cam::smooth((camera.changed.elapsed().as_secs_f32() / 0.5).clamp(0., 1.));
        let shot = Shot {
            pos: std::array::from_fn(|i| sky_cam::mix(camera.start.pos[i], camera.target.pos[i], t)),
            pitch: sky_cam::mix(camera.start.pitch, camera.target.pitch, t),
            heading: sky_cam::turn(camera.start.heading, camera.target.heading, t),
        };
        if t < 1. || camera.changed.elapsed() < Duration::from_millis(550) {
            sky_cam::apply(m, camera.id, shot);
        }
        let cinematic = m.call(n::IS_CINEMATIC_CAM_RENDERING, &Args::new()).is_some_and(|r| r.bool());
        if cinematic || camera.checked.elapsed() >= Duration::from_millis(250) {
            camera.checked = Instant::now();
            let displaced = sky_cam::view(m).is_none_or(|rendered| {
                (0..3).any(|axis| (rendered.pos[axis] - shot.pos[axis]).abs() > 0.6)
            });
            if cinematic || displaced {
                sky_cam::apply(m, camera.id, shot);
                sky_cam::with_ready(|| {
                    let _ = camera::set_cam_active(m, camera.id, true);
                    let _ = camera::render_script_cams(m, true, false, 0, true, false, 0);
                });
            }
        }
        self.keep_body(m);
    }

    pub(crate) fn stop(&mut self, m: &Mod) {
        self.update_actors(&[]);
        if let Some(camera) = self.camera.take() {
            sky_cam::with_ready(|| {
                let _ = camera::render_script_cams(m, false, false, 0, true, false, 0);
                let _ = camera::destroy_cam(m, camera.id, false);
            });
        }
        self.restore_body(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_shot_looks_along_the_row_normal() {
        let shot = view_towards([0., -5., 2.], [0., 0., 1.]).unwrap();
        assert_eq!(shot.heading, 0.);
        assert!(shot.pitch < 0.);
        assert!(view_towards([0.; 3], [0., 0., 1.]).is_none());
    }

    #[test]
    fn selection_actor_rectangle_uses_all_projected_corners() {
        assert_eq!(screen_rect(&[(0.2, 0.7), (0.32, 0.5), (0.23, 0.88)]), Some([0.2, 0.5, 0.32, 0.88]));
        assert_eq!(screen_rect(&[(0.2, 0.7)]), None);
    }
}
