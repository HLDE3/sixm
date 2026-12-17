use std::time::{Duration, Instant};
use larp_mod_api::{Args, Guid, Mod, game, natives as n, script::{camera, entity}};
use crate::sky_cam::{self, Shot};

#[derive(Default)]
pub(crate) struct Selection {
    camera: Option<Camera>,
    body: Option<(Guid, bool, bool)>,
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

impl Selection {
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
}
