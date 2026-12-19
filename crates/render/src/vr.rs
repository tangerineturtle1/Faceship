//! VR: the headset's session, the theater room and the screen, and the settings they follow
//! while the game runs (the launcher's VR page and the game's settings menu can change them,
//! and recentre the view).

use crate::renderer::{EYE_WORDS, Renderer};
use crate::room::Room;
use sb4_j3d::{feed, math};
use sb4_settings::{EyeResolution, VrSettings, VrTheme, VrView};
use sb4_xr::{Screen, Session, Xr};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

/// How often the settings file is looked at for changes.
const SETTINGS_CHECK: Duration = Duration::from_secs(1);

/// The game picture's width on the headset's screen is kept within these, in pixels.
const PICTURE_WIDTH: (u32, u32) = (1280, 3840);
/// How wide a headset's view is taken to be, in degrees, to share its pixels out.
const HEADSET_FOV: f32 = 100.0;
/// The picture has this many more pixels than the headset shows it with, for sharpness.
const OVERSAMPLE: f32 = 1.25;
/// The immersive view's scale: game units to the metre your head moves (Mario is about 170
/// units tall: about life size).
const IMMERSIVE_UNITS_PER_METRE: f32 = 100.0;
/// Full dive's near plane, in metres: the game's own is a metre in front of its camera, which at
/// Mario's eyes cut through his body. (Immersive keeps the game's, its camera being behind him.)
const NEAR: f32 = 0.1;
/// Full dive's comfort vignette: how fast it comes on and goes, a share of all of it a second;
/// and how long a snap turn keeps it on.
const VIGNETTE_IN: f32 = 4.0;
const VIGNETTE_OUT: f32 = 2.0;
const VIGNETTE_SNAP: Duration = Duration::from_millis(250);

/// Full dive's snap turn: the right stick pushed past this across turns once, and turns again
/// once it has come back under the other.
const SNAP_PUSH: f32 = 0.6;
const SNAP_BACK: f32 = 0.3;

pub(crate) struct Vr {
    xr: Xr,
    pub session: Session,
    pub room: Room,
    pub settings: VrSettings,
    pub screen: Screen,
    /// Each eye's picture, in pixels.
    pub eye_size: (u32, u32),
    /// The game's world all round, from its own camera, not the theater.
    pub immersive: bool,
    /// Full dive: from Mario's eyes, the right stick turning and the Nunchuk's stick moving him
    /// the way the head faces.
    pub dive: bool,
    settings_file: Option<PathBuf>,
    modified: Option<SystemTime>,
    checked: Instant,
    /// Set by the launcher's Recenter button.
    recenter: Recenter,
    /// Full dive's snap turn: the right stick is still pushed from the last one.
    snapped: bool,
    /// Full dive's comfort vignette: how much of it is on now (0 to 1), when that was worked
    /// out, and until when the last snap turn keeps it on.
    vignette: (f32, Instant, Option<Instant>),
    /// Immersive or full dive while the game is on a world map: the theater is shown instead,
    /// from Starship Mario's helm (see [`Vr::see_world_map`]).
    world_map: bool,
}

/// The screen at Starship Mario's helm, like a map projected over the wheel: its distance and
/// width, and how far over eye height its middle is (its foot just over the wheel's hub), in
/// metres.
const HELM_SCREEN: (f32, f32, f32) = (3.5, 3.6, 1.3);

/// What the launcher's Recenter button sets: a named event on Windows; on Linux a file it makes
/// beside the one the game keeps while it runs in VR (see `sb4_settings::vr_recenter_files`).
struct Recenter {
    #[cfg(windows)]
    event: HANDLE,
    #[cfg(not(windows))]
    files: (PathBuf, PathBuf),
}

impl Recenter {
    #[cfg(windows)]
    fn new() -> Recenter {
        let name: Vec<u16> = sb4_settings::VR_RECENTER_EVENT.encode_utf16().chain(std::iter::once(0)).collect();
        // Auto-reset: each press of the button recentres once.
        Recenter { event: unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) } }
    }

    #[cfg(not(windows))]
    fn new() -> Recenter {
        let files = sb4_settings::vr_recenter_files();
        let _ = std::fs::remove_file(&files.1);
        if let Err(e) = std::fs::write(&files.0, std::process::id().to_string()) {
            eprintln!("VR: the launcher's Recenter button will not reach the game ({}: {e})", files.0.display());
        }
        Recenter { files }
    }

    /// The button was pressed since last asked (each press once).
    #[cfg(windows)]
    fn asked(&self) -> bool {
        !self.event.is_null() && unsafe { WaitForSingleObject(self.event, 0) } == WAIT_OBJECT_0
    }

    #[cfg(not(windows))]
    fn asked(&self) -> bool {
        std::fs::remove_file(&self.files.1).is_ok()
    }
}

impl Drop for Recenter {
    fn drop(&mut self) {
        #[cfg(windows)]
        if !self.event.is_null() {
            unsafe { CloseHandle(self.event) };
        }
        #[cfg(not(windows))]
        {
            let _ = std::fs::remove_file(&self.files.0);
            let _ = std::fs::remove_file(&self.files.1);
        }
    }
}

impl Vr {
    /// Starts the session on the renderer's device (made through `xr`), and the room.
    pub fn start(
        xr: Xr,
        settings: VrSettings,
        renderer: &mut Renderer,
        game_files: PathBuf,
        hd_keys: Option<Arc<HashSet<u64>>>,
        settings_file: Option<PathBuf>,
    ) -> Result<Vr, String> {
        let (instance, physical_device, device, queue_family) = renderer.vulkan_handles();
        let mut session = xr.session(sb4_xr::Vulkan { instance, physical_device, device, queue_family })?;
        let dive = settings.view == VrView::FullDive;
        session.set_turning(dive);
        let eye_size = eye_size(&xr, &settings);
        let immersive = settings.view.all_round();
        if immersive {
            renderer.set_game_eyes(Some(eye_size))?;
        } else {
            renderer.set_eyes(Some(eye_size))?;
        }
        renderer.set_picture_size(Some(picture_size(&settings, eye_size)));
        // (All round, the screen's picture shows the settings menu on the panel while it is open.)
        renderer.set_vr_screen(true);
        sb4_input::set_vr_view(view_code(settings.view));
        sb4_input::set_vr_third_person(dive && settings.two_players);
        let room = Room::new(game_files, settings.theme, hd_keys, renderer.texture_pack());
        let recenter = Recenter::new();
        let modified = settings_file.as_ref().and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
        eprintln!(
            "VR: {} on {}, {}×{} per eye, {}",
            xr.headset_name,
            xr.runtime_name,
            eye_size.0,
            eye_size.1,
            if immersive { settings.view.label().to_lowercase() } else { format!("the {} theme", settings.theme.label()) }
        );
        Ok(Vr {
            screen: screen(&settings),
            xr,
            session,
            room,
            settings,
            eye_size,
            immersive,
            dive,
            settings_file,
            modified,
            checked: Instant::now(),
            recenter,
            snapped: false,
            vignette: (0.0, Instant::now(), None),
            world_map: false,
        })
    }

    /// The screen the controller's ray points at: the theater's, or all round the panel the
    /// game's interface is on (where the settings menu is shown too). While the game's pointer
    /// aims at the world, it points through the game's camera instead (see [`Vr::world_pointer`]).
    pub fn pointer_screen(&self) -> Screen {
        if !self.immersive {
            return self.screen;
        }
        let (width, distance) = (self.settings.panel_width, self.settings.panel_distance);
        Screen { width, height: width * 9.0 / 16.0, distance, radius: None, lift: 0.0 }
    }

    /// The right hand's `aim` (where it is and which way it points, in the seat's space) in the
    /// game's camera's space, as the eyes see it (see [`Vr::world_pointer`]): where, in the game's
    /// units, and which way.
    pub fn aim_in_camera(&self, aim: ([f32; 3], [f32; 3]), middle: [f32; 3], head: Option<[f32; 4]>) -> ([f32; 3], [f32; 3]) {
        let (mut at, mut along) = aim;
        if self.dive {
            at = [at[0] - middle[0], at[1] - middle[1], at[2] - middle[2]];
        }
        if let Some(h) = head {
            let back = [-h[0], -h[1], -h[2], h[3]];
            (at, along) = (quat_turn(back, at), quat_turn(back, along));
        }
        (at.map(|v| v * IMMERSIVE_UNITS_PER_METRE), along)
    }

    /// All round, while the game's pointer aims at the world: where the right hand's `aim` (where
    /// it is and which way it points, in the seat's space) points in the game's picture (as a
    /// pointer has it, -1 to 1 across and down), through the game's camera as the eyes see it
    /// (`middle` between the eyes, the game's camera turned by `head` in full dive, its `lens`).
    /// Aimed `reach` metres out from the hand. `None` where that is off the picture; with it, how
    /// far ahead of the game's camera that is (metres), for the cursor to be seen there.
    pub fn world_pointer(&self, aim: ([f32; 3], [f32; 3]), middle: [f32; 3], head: Option<[f32; 4]>, lens: [f32; 4], reach: f32) -> Option<([f32; 2], f32)> {
        let (at, along) = aim;
        let mut p = [0, 1, 2].map(|k| at[k] + along[k] * reach);
        if self.dive {
            p = [p[0] - middle[0], p[1] - middle[1], p[2] - middle[2]];
        }
        if let Some(h) = head {
            p = quat_turn([-h[0], -h[1], -h[2], h[3]], p);
        }
        picture_place(p, lens).map(|place| (place, -p[2]))
    }

    /// Full dive: hands the game the head's turn and how wide the headset sees, for its camera.
    pub fn see_head(&mut self, views: Option<&[sb4_xr::View; 2]>) {
        match views.filter(|_| self.dive) {
            Some(views) => {
                let (head, across) = head_of(views);
                sb4_input::set_vr_head(Some((head, across)));
            }
            None => sb4_input::set_vr_head(None),
        }
    }

    /// Full dive: hands the game where the hands are from the head (between the eyes), for
    /// Mario's gloves.
    pub fn see_hands(&self, views: Option<&[sb4_xr::View; 2]>, hands: [Option<([f32; 3], [f32; 4])>; 2]) {
        let Some(views) = views.filter(|_| self.dive) else {
            sb4_input::set_vr_hands([None, None]);
            return;
        };
        let [a, b] = views.map(|v| v.pose.position);
        let head = [(a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0];
        sb4_input::set_vr_hands(hands.map(|hand| hand.map(|(at, turn)| ([at[0] - head[0], at[1] - head[1], at[2] - head[2]], turn))));
    }

    /// Full dive: turns the player by the right stick across (`turn`, -1 left to 1 right),
    /// smoothly or in steps as the settings say.
    pub fn turn(&mut self, turn: f32) {
        if !self.dive {
            sb4_input::vr_turn(0.0);
            return;
        }
        if !self.settings.snap_turn {
            sb4_input::vr_turn(turn * self.settings.turn_speed.to_radians());
            return;
        }
        sb4_input::vr_turn(0.0);
        if self.snapped {
            self.snapped = turn.abs() > SNAP_BACK;
        } else if turn.abs() > SNAP_PUSH {
            self.snapped = true;
            sb4_input::vr_snap(turn.signum() * self.settings.snap_angle.to_radians());
            self.vignette.2 = Some(Instant::now() + VIGNETTE_SNAP);
        }
    }

    /// Full dive's comfort vignette: how strong it is now, from how hard the player turns (the
    /// right stick across, `turn`) and moves (the Nunchuk's stick), coming on and going smoothly.
    /// 0 when it is off, outside full dive, or while the game's camera is its own (`in_play`).
    pub fn vignette(&mut self, turn: f32, stick: [f32; 2], in_play: bool) -> f32 {
        let now = Instant::now();
        let (on, then, snap) = self.vignette;
        let dt = now.duration_since(then).as_secs_f32().min(0.1);
        let snapping = snap.is_some_and(|until| now < until);
        let moving = if self.settings.snap_turn { 0.0 } else { turn.abs() }.max(stick[0].hypot(stick[1])).min(1.0);
        let wanted = if in_play && self.dive { if snapping { 1.0 } else { moving } } else { 0.0 };
        let next = if wanted > on { (on + VIGNETTE_IN * dt).min(wanted) } else { (on - VIGNETTE_OUT * dt).max(wanted) };
        self.vignette = (next, now, snap.filter(|_| snapping));
        next * self.settings.vignette
    }

    /// The launcher's Recenter button was pressed since last asked.
    pub fn recenter_asked(&self) -> bool {
        self.recenter.asked()
    }

    /// Follows changes to the VR settings made while the game runs: the theme, the screen, and
    /// the eyes' resolution.
    pub fn follow_settings(&mut self, renderer: &mut Renderer) {
        if self.checked.elapsed() < SETTINGS_CHECK {
            return;
        }
        self.checked = Instant::now();
        let Some(file) = &self.settings_file else { return };
        let modified = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if modified.is_none() || modified == self.modified {
            return;
        }
        self.modified = modified;
        let Ok(new) = sb4_settings::Settings::load_from(file).map(|s| s.vr) else { return };
        self.apply(new, renderer);
    }

    /// Puts `new` in effect now: the theme, the screen, and the eyes' resolution. (Whether VR is
    /// on at all is for the next start.)
    pub fn apply(&mut self, new: VrSettings, renderer: &mut Renderer) {
        if new == self.settings {
            return;
        }
        self.settings = new;
        self.put(renderer);
    }

    /// Immersive and full dive: while the game is on a world map (`on`), the theater is shown
    /// instead, from Starship Mario's helm, as if picking the galaxy from its deck; the view
    /// chosen comes back as the game leaves the map.
    pub fn see_world_map(&mut self, on: bool, renderer: &mut Renderer) {
        let forced = on && self.settings.view.all_round();
        if forced != self.world_map {
            self.world_map = forced;
            self.put(renderer);
        }
    }

    /// The settings as shown now: the player's, or on a world map the theater on Starship Mario.
    fn shown(&self) -> VrSettings {
        if !self.world_map {
            return self.settings.clone();
        }
        let (screen_distance, screen_width, _) = HELM_SCREEN;
        VrSettings { view: VrView::Theater, theme: VrTheme::Starship, screen_distance, screen_width, ..self.settings.clone() }
    }

    /// Puts what is shown in effect (see [`Vr::shown`]).
    fn put(&mut self, renderer: &mut Renderer) {
        let new = self.shown();
        self.room.set_theme(new.theme);
        self.room.set_helm(self.world_map);
        self.screen = Screen { lift: if self.world_map { HELM_SCREEN.2 } else { 0.0 }, ..screen(&new) };
        let eyes = eye_size(&self.xr, &new);
        let immersive = new.view.all_round();
        if immersive != self.immersive {
            // The eyes' render targets are made again for the other view.
            let made = if immersive { renderer.set_game_eyes(Some(eyes)) } else { renderer.set_eyes(Some(eyes)) };
            match made {
                Ok(()) => (self.eye_size, self.immersive) = (eyes, immersive),
                Err(e) => eprintln!("VR: {e}"),
            }
        }
        self.dive = self.immersive && new.view == VrView::FullDive;
        self.session.set_turning(self.dive);
        sb4_input::set_vr_third_person(self.dive && new.two_players);
        sb4_input::vr_turn(0.0);
        sb4_input::set_vr_view(if self.immersive { view_code(new.view) } else { sb4_input::VR_THEATER });
        if eyes != self.eye_size {
            let made = if self.immersive { renderer.set_game_eyes(Some(eyes)) } else { renderer.set_eyes(Some(eyes)) };
            match made {
                Ok(()) => self.eye_size = eyes,
                Err(e) => eprintln!("VR: {e}"),
            }
        }
        renderer.set_picture_size(Some(picture_size(&new, self.eye_size)));
    }

    /// The settings file was just written with what is in effect: nothing there to follow.
    pub fn saw_settings_file(&mut self) {
        self.modified = self.settings_file.as_ref().and_then(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok());
    }
}

/// The immersive view's words for an eye (see `sb4_gx::frame::Blocks::eye`): from the game's
/// view to where the eye is (your head's place and turn since the view was put straight, in the
/// game's units), and the eye's own lens. In full dive the head's place is left out (`middle`:
/// halfway between the eyes): the eyes stay where Mario's are, as far apart as the player's,
/// and the head only turns them, so leaning never takes them out of his head. With `head` (full
/// dive, the game's camera turned by the head: its turn for this frame), only the head's turn
/// since is left to the eye.
pub(crate) fn immersive_eye(view: &sb4_xr::View, dive: bool, middle: [f32; 3], panel: &Screen, head: Option<[f32; 4]>, game_lens: Option<[f32; 4]>, cursor_at: Option<f32>, pointer: Option<[f32; 2]>) -> [f32; EYE_WORDS] {
    let (o, p) = (view.pose.orientation, view.pose.position);
    let (mut q, mut p) = ([o.x, o.y, o.z, o.w], [p.x, p.y, p.z]);
    if dive {
        p = [p[0] - middle[0], p[1] - middle[1], p[2] - middle[2]];
    }
    if let Some(h) = head {
        let back = [-h[0], -h[1], -h[2], h[3]];
        (q, p) = (quat_mul(back, q), quat_turn(back, p));
    }
    let k = IMMERSIVE_UNITS_PER_METRE;
    let eye = math::from_pose(q, [p[0] * k, p[1] * k, p[2] * k]);
    let to_eye = math::inverse(&eye).unwrap_or(math::IDENTITY);
    let fov = view.fov;
    // (Only the first four parameters: the game's own near and far planes, and its depth, stay.)
    let lens = feed::perspective(fov.angle_left, fov.angle_right, fov.angle_up, fov.angle_down, 1.0, 2.0);
    let mut words = [0.0; EYE_WORDS];
    for (r, row) in to_eye.iter().enumerate() {
        words[r * 4..r * 4 + 4].copy_from_slice(row);
    }
    words[12..16].copy_from_slice(&lens[..4]);
    words[16] = panel.width / 2.0 * k;
    words[17] = panel.height / 2.0 * k;
    words[18] = panel.distance * k;
    words[19] = if dive { NEAR * k } else { 0.0 };
    // The panel the game's whole view spans, as far off as the cursor's aim (or the interface's
    // panel): what is drawn on it is seen where the game's camera sees that place on its picture,
    // at that depth.
    let distance = cursor_at.filter(|d| *d > NEAR).unwrap_or(panel.distance);
    let (across, up) = game_lens.filter(|l| l[0] > 0.0 && l[2] > 0.0).map_or((panel.width / 2.0, panel.height / 2.0), |l| (distance / l[0], distance / l[2]));
    words[20] = across * k;
    words[21] = up * k;
    words[22] = distance * k;
    // Where the first player's cursor points on the game's picture (across and up), to be drawn
    // smaller about.
    let [across, down] = pointer.unwrap_or([0.0; 2]);
    words[23] = across;
    words[24] = -down;
    words[25] = CURSOR_SIZE;
    words
}

/// Halfway between the two eyes, in the seat's space.
pub(crate) fn between_eyes(views: &[sb4_xr::View; 2]) -> [f32; 3] {
    let [a, b] = views.map(|v| v.pose.position);
    [(a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0]
}

/// The head's turn, as a quaternion (x, y, z, w) in the seat's space (the two eyes' between
/// them), and how wide the headset sees across from straight ahead (the tangent of the wider
/// side's half angle, both eyes together).
pub(crate) fn head_of(views: &[sb4_xr::View; 2]) -> ([f32; 4], f32) {
    let [a, b] = views.map(|v| v.pose.orientation);
    // (The same way round, so that the sum is halfway.)
    let sign = if a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w < 0.0 { -1.0 } else { 1.0 };
    let sum = [a.x + sign * b.x, a.y + sign * b.y, a.z + sign * b.z, a.w + sign * b.w];
    let length = sum.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    let across = views.iter().flat_map(|v| [(-v.fov.angle_left).tan(), v.fov.angle_right.tan()]).fold(0.0f32, f32::max);
    (sum.map(|v| v / length), across)
}

/// Where the eye looks straight ahead in its picture, across and down (0 to 1): the middle of
/// its lens, off centre as a headset's is.
pub(crate) fn lens_middle(view: &sb4_xr::View) -> [f32; 2] {
    let f = view.fov;
    let (left, right, up, down) = ((-f.angle_left).tan(), f.angle_right.tan(), f.angle_up.tan(), (-f.angle_down).tan());
    [left / (left + right).max(1e-6), up / (up + down).max(1e-6)]
}

/// `a` then `b` (the quaternions x, y, z, w multiplied: `a b`).
fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// `v` turned by the quaternion `q` (x, y, z, w).
fn quat_turn(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let r = quat_mul(quat_mul(q, [v[0], v[1], v[2], 0.0]), [-q[0], -q[1], -q[2], q[3]]);
    [r[0], r[1], r[2]]
}

/// The view's code for the game (see `sb4_input::vr_view`).
fn view_code(view: VrView) -> u8 {
    match view {
        VrView::Theater => sb4_input::VR_THEATER,
        VrView::Immersive => sb4_input::VR_IMMERSIVE,
        VrView::FullDive => sb4_input::VR_FULL_DIVE,
    }
}

/// Where a point in the game camera's space (x right, y up, looking down -z) falls on its
/// picture through `lens` (the projection's first four words), as a pointer has it: -1 to 1
/// across and down. `None` behind the camera or off the picture.
pub(crate) fn picture_place(p: [f32; 3], lens: [f32; 4]) -> Option<[f32; 2]> {
    if p[2] > -1e-4 {
        return None;
    }
    let w = -p[2];
    let place = [(lens[0] * p[0] + lens[1] * p[2]) / w, -(lens[2] * p[1] + lens[3] * p[2]) / w];
    place.iter().all(|v| (-1.0..=1.0).contains(v)).then_some(place)
}

/// Aiming at the world: the first player's cursor is drawn this size of the game's own.
const CURSOR_SIZE: f32 = 0.5;

/// Aiming at the world: the right hand's ray is taken to meet it this far out where the game
/// finds nothing on it (the sky), in metres.
pub(crate) const AIM_REACH: f32 = 30.0;

/// The screen the settings describe.
fn screen(settings: &VrSettings) -> Screen {
    Screen {
        width: settings.screen_width,
        height: settings.screen_height(),
        distance: settings.screen_distance,
        radius: settings.curve_radius(),
        lift: 0.0,
    }
}

/// Each eye's picture size: the runtime's recommendation, or the fixed size chosen (never
/// more than the headset takes).
fn eye_size(xr: &Xr, settings: &VrSettings) -> (u32, u32) {
    let (max_w, max_h) = xr.max_eye_size();
    let (w, h) = match settings.eye_resolution {
        EyeResolution::Auto => xr.recommended_eye_size(),
        EyeResolution::Fixed { width, height } => (width, height),
    };
    let fit = |v: u32, max: u32| if max > 0 { v.min(max) } else { v };
    (fit(w, max_w).max(64), fit(h, max_h).max(64))
}

/// How many pixels the game's picture has: as many as the headset gives the screen across the
/// part of the view it fills, a little more for sharpness, at 16:9.
fn picture_size(settings: &VrSettings, eye: (u32, u32)) -> (u32, u32) {
    let share = (settings.degrees_wide() / HEADSET_FOV).min(1.0);
    let width = (eye.0 as f32 * share * OVERSAMPLE) as u32;
    let width = width.clamp(PICTURE_WIDTH.0, PICTURE_WIDTH.1).next_multiple_of(16);
    (width, (width * 9).div_ceil(16))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANEL: Screen = Screen { width: 2.2, height: 2.2 * 9.0 / 16.0, distance: 2.0, radius: None, lift: 0.0 };

    fn view(yaw: f32, at: [f32; 3]) -> sb4_xr::View {
        let (s, c) = ((yaw / 2.0).sin(), (yaw / 2.0).cos());
        sb4_xr::View {
            pose: sb4_xr::Posef { orientation: sb4_xr::Quaternionf { x: 0.0, y: s, z: 0.0, w: c }, position: sb4_xr::Vector3f { x: at[0], y: at[1], z: at[2] } },
            fov: sb4_xr::Fovf { angle_left: -0.9, angle_right: 0.8, angle_up: 0.85, angle_down: -0.95 },
        }
    }

    fn immersive_eye_test(v: &sb4_xr::View) -> [f32; EYE_WORDS] {
        immersive_eye(v, false, [0.0; 3], &PANEL, None, None, None, None)
    }

    fn through(words: &[f32; EYE_WORDS], p: [f32; 3]) -> [f32; 3] {
        let row = |r: usize| words[r * 4] * p[0] + words[r * 4 + 1] * p[1] + words[r * 4 + 2] * p[2] + words[r * 4 + 3];
        [row(0), row(1), row(2)]
    }

    #[test]
    fn a_point_falls_on_the_picture_where_the_games_camera_sees_it() {
        // Ninety degrees across and up: a point as far right as ahead is at the right edge.
        let lens = [1.0, 0.0, 1.0, 0.0];
        assert_eq!(picture_place([0.0, 0.0, -5.0], lens), Some([0.0, 0.0]));
        let right_up = picture_place([2.5, 2.5, -5.0], lens).unwrap();
        assert!((right_up[0] - 0.5).abs() < 1e-5 && (right_up[1] + 0.5).abs() < 1e-5, "up is negative: {right_up:?}");
        assert_eq!(picture_place([0.0, 0.0, 5.0], lens), None, "behind");
        assert_eq!(picture_place([6.0, 0.0, -5.0], lens), None, "off the side");
    }

    #[test]
    fn the_cursors_panel_spans_the_games_view_at_the_panels_distance() {
        let lens = [1.5, 0.0, 2.0, 0.0];
        let words = immersive_eye(&view(0.0, [0.0; 3]), true, [0.0; 3], &PANEL, None, Some(lens), None, None);
        let k = IMMERSIVE_UNITS_PER_METRE;
        assert!((words[20] - PANEL.distance / 1.5 * k).abs() < 1e-3 && (words[21] - PANEL.distance / 2.0 * k).abs() < 1e-3);
        assert!((words[22] - PANEL.distance * k).abs() < 1e-3);
    }

    #[test]
    fn in_full_dive_the_head_turns_the_eyes_but_does_not_move_them() {
        // The head leant 30 cm to the right, the eyes 6.4 cm apart: the left eye stays 3.2 cm left
        // of Mario's eyes, wherever the head is.
        let (left, right) = (view(0.0, [0.268, 0.1, 0.0]), view(0.0, [0.332, 0.1, 0.0]));
        let middle = between_eyes(&[left, right]);
        let words = immersive_eye(&left, true, middle, &PANEL, None, None, None, None);
        let seen = through(&words, [0.0, 0.0, -300.0]);
        assert!((seen[0] - 3.2).abs() < 1e-3 && seen[1].abs() < 1e-3, "{seen:?}");
        // Its near plane is close in full dive, and the game's own in immersive.
        assert!(words[19] > 0.0 && immersive_eye(&left, false, middle, &PANEL, None, None, None, None)[19] == 0.0);
    }

    #[test]
    fn with_the_camera_turned_by_the_head_only_the_turn_since_is_left_to_the_eye() {
        // The head turned 90° left, and the game's camera with it: what is ahead in its view is
        // ahead of the eye.
        let turned = view(std::f32::consts::FRAC_PI_2, [0.0; 3]);
        let views = [turned, turned];
        let (head, across) = head_of(&views);
        assert!((across - 0.9f32.tan()).abs() < 1e-4, "{across}");
        let words = immersive_eye(&turned, true, between_eyes(&views), &PANEL, Some(head), None, None, None);
        let seen = through(&words, [0.0, 0.0, -300.0]);
        assert!((seen[2] + 300.0).abs() < 1e-2 && seen[0].abs() < 1e-2, "{seen:?}");
        // Turned a further 10° left since: what is ahead in its view is 10° to the right.
        let further = view(std::f32::consts::FRAC_PI_2 + 10f32.to_radians(), [0.0; 3]);
        let words = immersive_eye(&further, true, between_eyes(&views), &PANEL, Some(head), None, None, None);
        let seen = through(&words, [0.0, 0.0, -300.0]);
        assert!((seen[0].atan2(-seen[2]).to_degrees() - 10.0).abs() < 1e-2, "{seen:?}");
    }

    #[test]
    fn the_immersive_eye_sees_the_games_view_from_where_the_head_is() {
        // Looking straight ahead from where the view was put straight: the game's view as it is.
        let still = immersive_eye_test(&view(0.0, [0.0, 0.0, 0.0]));
        let ahead = through(&still, [10.0, 20.0, -300.0]);
        assert!(ahead.iter().zip([10.0, 20.0, -300.0]).all(|(a, b)| (a - b).abs() < 1e-3), "{ahead:?}");
        // The lens is the headset's, off centre as its is.
        assert!(still[12] > 0.0 && still[13] != 0.0 && still[14] > 0.0 && still[15] != 0.0);
        // Turned 90° left: what was to the left is now ahead.
        let left = immersive_eye_test(&view(std::f32::consts::FRAC_PI_2, [0.0, 0.0, 0.0]));
        let seen = through(&left, [-300.0, 0.0, 0.0]);
        assert!((seen[2] + 300.0).abs() < 1e-2 && seen[0].abs() < 1e-2, "{seen:?}");
        // A step of 10 cm to the right: what was ahead is 10 units to the left of the eye.
        let stepped = immersive_eye_test(&view(0.0, [0.1, 0.0, 0.0]));
        let moved = through(&stepped, [0.0, 0.0, -300.0]);
        assert!((moved[0] + 10.0).abs() < 1e-3, "{moved:?}");
    }

    #[test]
    fn the_picture_follows_how_much_of_the_view_the_screen_fills() {
        let mut s = VrSettings::default();
        // 4 m at 3 m, slightly curved: about 68° of a 2064-pixel eye.
        let (w, h) = picture_size(&s, (2064, 2208));
        assert!((1700..=1900).contains(&w), "{w}");
        assert_eq!(h, (w * 9).div_ceil(16));
        s.screen_width = 8.0;
        s.screen_distance = 0.6;
        assert_eq!(picture_size(&s, (2064, 2208)).0, 2592);
        s.screen_width = 1.0;
        s.screen_distance = 6.0;
        assert_eq!(picture_size(&s, (1440, 1600)).0, PICTURE_WIDTH.0);
    }
}
