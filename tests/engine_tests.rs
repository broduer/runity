use std::cell::{Cell, RefCell};
use std::rc::Rc;

use runity::animation::*;
use runity::audio::AudioCommands;
use runity::core::*;
use runity::ecs::*;
use runity::engine::*;
use runity::math::*;
use runity::physics::*;
use runity::render::{
    BackgroundMode, Camera, CameraClearFlags, Material, Mesh, MeshFilter, MeshRenderer,
};
use runity::tilemap::{Tile, Tilemap, TilemapRenderer};
use runity::ui::*;

type Log = Rc<RefCell<Vec<String>>>;

struct Recorder {
    name: String,
    log: Log,
    fixed: Rc<Cell<u32>>,
}

impl Recorder {
    fn new(name: &str, log: &Log) -> Self {
        Self {
            name: name.to_string(),
            log: log.clone(),
            fixed: Rc::new(Cell::new(0)),
        }
    }
    fn push(&self, event: &str) {
        self.log.borrow_mut().push(format!("{}:{event}", self.name));
    }
}

impl Behaviour for Recorder {
    fn awake(&mut self, _e: &mut Engine, _id: Entity) {
        self.push("awake");
    }
    fn on_enable(&mut self, _e: &mut Engine, _id: Entity) {
        self.push("enable");
    }
    fn start(&mut self, _e: &mut Engine, _id: Entity) {
        self.push("start");
    }
    fn update(&mut self, _e: &mut Engine, _id: Entity) {
        self.push("update");
    }
    fn fixed_update(&mut self, _e: &mut Engine, _id: Entity) {
        self.fixed.set(self.fixed.get() + 1);
        self.push("fixed");
    }
    fn late_update(&mut self, _e: &mut Engine, _id: Entity) {
        self.push("late");
    }
    fn on_disable(&mut self, _e: &mut Engine, _id: Entity) {
        self.push("disable");
    }
    fn on_destroy(&mut self, _e: &mut Engine, _id: Entity) {
        self.push("destroy");
    }
}

#[test]
fn lifecycle_order_first_tick_and_enable_disable() {
    let mut engine = Engine::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let a = engine.scene.create_game_object("A");
    let b = engine.scene.create_game_object("B");
    assert!(engine.add_behaviour(a, Recorder::new("A", &log)));
    assert!(engine.add_behaviour(b, Recorder::new("B", &log)));
    assert_eq!(engine.behaviour_count(a), 1);

    engine.update(0.016);
    let expect = [
        "A:awake", "A:enable", "A:start", "B:awake", "B:enable", "B:start", "A:update", "B:update",
        "A:late", "B:late",
    ];
    assert_eq!(*log.borrow(), expect.to_vec());

    // Disabling an object calls on_disable and stops Update/LateUpdate. The second 0.016 s
    // frame crosses the 0.02 s fixed boundary, so B also receives one FixedUpdate.
    log.borrow_mut().clear();
    engine.scene.set_active(a, false);
    engine.update(0.016);
    assert_eq!(
        *log.borrow(),
        vec!["A:disable", "B:update", "B:fixed", "B:late"]
    );

    // Re-enabling calls on_enable again but not awake/start; both scripts get FixedUpdate.
    log.borrow_mut().clear();
    engine.scene.set_active(a, true);
    engine.update(0.016);
    assert_eq!(
        *log.borrow(),
        vec!["A:enable", "A:update", "B:update", "A:fixed", "B:fixed", "A:late", "B:late"]
    );
}

#[test]
fn inactive_object_scripts_wait_until_enabled() {
    let mut engine = Engine::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let a = engine.scene.create_game_object("Dormant");
    engine.scene.set_active(a, false);
    engine.add_behaviour(a, Recorder::new("D", &log));
    engine.update(0.016);
    engine.update(0.016);
    assert!(
        log.borrow().is_empty(),
        "inactive script must not run: {:?}",
        log.borrow()
    );

    engine.scene.set_active(a, true);
    engine.update(0.016);
    assert_eq!(
        *log.borrow(),
        vec!["D:awake", "D:enable", "D:start", "D:update", "D:fixed", "D:late"]
    );
}

#[test]
fn fixed_update_count_and_frame_spike_cap() {
    let mut engine = Engine::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let e = engine.scene.create_game_object("Actor");
    let rec = Recorder::new("F", &log);
    let fixed = rec.fixed.clone();
    engine.add_behaviour(e, rec);
    engine.time.fixed_delta_time = 0.02;
    engine.time.max_fixed_steps = 8;

    engine.update(0.05);
    assert_eq!(
        fixed.get(),
        2,
        "0.05s at 0.02s steps should run 2 fixed steps"
    );

    // Zero time scale pauses fixed updates and Update still runs.
    engine.time.time_scale = 0.0;
    engine.update(0.05);
    assert_eq!(fixed.get(), 2, "time_scale 0 must not advance fixed time");

    // A huge frame spike is clamped to the maximum number of fixed steps.
    engine.time.time_scale = 1.0;
    let before = fixed.get();
    engine.update(1000.0);
    let ran = fixed.get() - before;
    assert!(
        ran >= 7 && ran <= 8,
        "frame spike must be capped at max_fixed_steps=8, ran {ran}"
    );
    assert!(engine.time.delta_time <= engine.time.maximum_delta_time + 1e-6);
}

struct Mover;
impl Behaviour for Mover {
    fn update(&mut self, engine: &mut Engine, entity: Entity) {
        let p = engine.scene.position(entity);
        engine
            .scene
            .set_position(entity, p + Vec3::new(0.5, 0.0, 0.0));
    }
}

struct DestroyOnStart {
    target: Rc<Cell<Option<Entity>>>,
}
impl Behaviour for DestroyOnStart {
    fn start(&mut self, engine: &mut Engine, _entity: Entity) {
        if let Some(target) = self.target.get() {
            engine.destroy(target);
        }
    }
}

#[test]
fn script_movement_and_deferred_destroy() {
    let mut engine = Engine::new();
    let mover = engine.scene.create_game_object("Mover");
    engine.add_behaviour(mover, Mover);
    engine.update(0.016);
    engine.update(0.016);
    assert!((engine.scene.position(mover).x - 1.0).abs() < 1e-5);

    let victim = engine.scene.create_game_object("Victim");
    let child = engine.scene.create_child(victim, "Child").unwrap();
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    engine.add_behaviour(victim, Recorder::new("V", &log));
    engine.add_behaviour(child, Recorder::new("C", &log));
    // Warm up the scripts so they are awake before destruction.
    engine.update(0.016);
    log.borrow_mut().clear();

    let target = Rc::new(Cell::new(Some(victim)));
    let killer = engine.scene.create_game_object("Killer");
    engine.add_behaviour(killer, DestroyOnStart { target });
    engine.update(0.016);
    assert!(
        !engine.scene.contains(victim),
        "victim destroyed at end of frame"
    );
    assert!(engine.scene.contains(mover), "unrelated objects stay alive");
    let log_ref = log.borrow();
    assert!(
        log_ref.contains(&"V:disable".to_string()),
        "on_disable called: {log_ref:?}"
    );
    assert!(
        log_ref.contains(&"V:destroy".to_string()),
        "on_destroy called: {log_ref:?}"
    );
    assert!(
        log_ref.contains(&"C:destroy".to_string()),
        "child on_destroy called: {log_ref:?}"
    );
}

#[test]
fn coroutine_wait_seconds_frames_until_and_stop() {
    let mut engine = Engine::new();
    let log_seconds: Log = Rc::new(RefCell::new(Vec::new()));
    let log_until: Log = Rc::new(RefCell::new(Vec::new()));
    let runner = engine.scene.create_game_object("Runner");
    struct CoroutineBehaviour {
        log_seconds: Log,
        log_until: Log,
    }
    impl Behaviour for CoroutineBehaviour {
        fn start(&mut self, engine: &mut Engine, _entity: Entity) {
            let log = self.log_seconds.clone();
            engine.start_coroutine(move |_engine| {
                log.borrow_mut().push("c0".to_string());
                CoroutineAction::WaitSeconds(0.1)
            });
            let log_b = self.log_until.clone();
            engine.start_coroutine(move |engine| {
                log_b
                    .borrow_mut()
                    .push(format!("t:{:.2}", engine.time.time));
                if engine.time.time >= 0.5 {
                    log_b.borrow_mut().push("done".to_string());
                    CoroutineAction::Stop
                } else {
                    CoroutineAction::WaitFrames(2)
                }
            });
        }
    }
    engine.add_behaviour(
        runner,
        CoroutineBehaviour {
            log_seconds: log_seconds.clone(),
            log_until: log_until.clone(),
        },
    );

    // After 3 frames the seconds coroutine has run once and is still waiting.
    engine.run_for(0.06, 0.02);
    assert_eq!(*log_seconds.borrow(), vec!["c0"]);
    assert!(
        !log_until.borrow().iter().any(|s| s == "done"),
        "not done early: {:?}",
        log_until.borrow()
    );
    // WaitFrames(2) means it first resumes on frame 4 (time 0.08).
    assert_eq!(
        log_until.borrow().first().map(|s| s.as_str()),
        Some("t:0.02")
    );

    engine.run_for(1.0, 0.02);
    {
        let until = log_until.borrow();
        assert_eq!(
            until.last().map(|s| s.as_str()),
            Some("done"),
            "WaitUntil coroutine finishes after 0.5 s: {until:?}"
        );
        let resumed = until.iter().filter(|s| s.starts_with("t:")).count();
        assert!(
            resumed >= 8 && resumed <= 10,
            "WaitFrames(2) should resume every 3 frames, resumed {resumed}: {until:?}"
        );
        // WaitSeconds(0.1) repeated roughly once per 0.1 s over ~1 s.
        let count = log_seconds.borrow().len();
        assert!(
            count >= 9 && count <= 12,
            "WaitSeconds(0.1) repeat count {count}"
        );
    }
    engine.update(0.02);
    assert_eq!(
        engine.coroutine_count(),
        1,
        "stopped coroutine removed, only the repeating one remains"
    );

    // Explicit stop_coroutine.
    let counter = Rc::new(Cell::new(0u32));
    let c = counter.clone();
    let handle = engine.start_coroutine(move |_| {
        c.set(c.get() + 1);
        CoroutineAction::Continue
    });
    engine.update(0.02);
    engine.update(0.02);
    assert_eq!(counter.get(), 2);
    assert!(engine.stop_coroutine(handle));
    engine.update(0.02);
    assert_eq!(counter.get(), 2, "stopped coroutine must not run again");
}

struct UiRecorder {
    log: Log,
}
impl Behaviour for UiRecorder {
    fn on_ui_event(&mut self, _engine: &mut Engine, _entity: Entity, event: &UiEvent) {
        if event.kind == UiEventKind::Click {
            self.log.borrow_mut().push("ui:click".to_string());
        }
    }
}

#[test]
fn ui_click_reaches_script_callback() {
    let mut engine = Engine::new();
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let canvas = engine.scene.create_game_object("Canvas");
    engine.scene.get_mut(canvas).unwrap().add(Canvas::new());
    let button = engine.scene.create_child(canvas, "Play").unwrap();
    {
        let obj = engine.scene.get_mut(button).unwrap();
        obj.add(RectTransform::top_left(Vec2::new(120.0, 60.0), 10.0));
        obj.add(Image::colored(Color::from_rgb8(80, 140, 220)));
        obj.add(Button::new());
        obj.add(Text::new("PLAY", 18.0));
    }
    engine.add_behaviour(button, UiRecorder { log: log.clone() });

    // UI pixel space origin is bottom-left, so the top-left button covers y 230..290 at x 10..130.
    engine.input.set_mouse_position(Vec2::new(50.0, 260.0));
    engine.input.mouse_press(MouseButton::Left);
    engine.update(0.016);
    engine.input.mouse_release(MouseButton::Left);
    engine.update(0.016);
    assert!(
        log.borrow().iter().any(|s| s == "ui:click"),
        "button click should call on_ui_event: {:?}",
        log.borrow()
    );
    assert_eq!(engine.ui.clicked, Some(button));

    engine.create_camera();
    let image = engine.render(200, 150).unwrap();
    assert!(
        engine.last_render_stats.ui_elements >= 1,
        "UI elements rendered: {}",
        engine.last_render_stats.ui_elements
    );
    assert!(
        image.pixels.iter().any(|c| c.b > c.r + 0.1),
        "button color should appear in render"
    );
}

#[test]
fn collision_callback_from_falling_body() {
    let mut engine = Engine::new();
    let floor = engine.scene.create_game_object("Floor");
    engine.scene.get_mut(floor).unwrap().add(Collider::plane());
    let ball = engine.scene.create_game_object("Ball");
    engine.scene.set_position(ball, Vec3::new(0.0, 1.5, 0.0));
    {
        let obj = engine.scene.get_mut(ball).unwrap();
        obj.add(Rigidbody::dynamic(1.0));
        obj.add(Collider::sphere(0.5));
    }
    struct HitRecorder {
        log: Log,
    }
    impl Behaviour for HitRecorder {
        fn on_collision_enter(
            &mut self,
            _engine: &mut Engine,
            _entity: Entity,
            collision: &Collision,
        ) {
            self.log
                .borrow_mut()
                .push(format!("hit:{}", collision.other));
        }
        fn on_collision_exit(
            &mut self,
            _engine: &mut Engine,
            _entity: Entity,
            _collision: &Collision,
        ) {
            self.log.borrow_mut().push("exit".to_string());
        }
    }
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    engine.add_behaviour(ball, HitRecorder { log: log.clone() });
    engine.run_for(1.2, 1.0 / 60.0);
    let hit = format!("hit:{floor}");
    assert!(
        log.borrow().contains(&hit),
        "collision enter callback expected {hit}, log {:?}",
        log.borrow()
    );
    let y = engine.scene.position(ball).y;
    assert!((y - 0.5).abs() < 0.08, "ball should rest on floor, y={y}");
}

struct QuitRecorder {
    log: Log,
}
impl Behaviour for QuitRecorder {
    fn on_application_quit(&mut self, _engine: &mut Engine, _entity: Entity) {
        self.log.borrow_mut().push("quit".to_string());
    }
}

#[test]
fn quit_calls_application_quit_callbacks() {
    let mut engine = Engine::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let e = engine.scene.create_game_object("Q");
    engine.add_behaviour(e, QuitRecorder { log: log.clone() });
    engine.update(0.016);
    assert!(!engine.quit_requested);
    engine.quit();
    assert!(engine.quit_requested);
    assert_eq!(*log.borrow(), vec!["quit"]);
}

struct ClickCounter(Rc<Cell<u32>>);

impl Behaviour for ClickCounter {
    fn on_ui_event(&mut self, _engine: &mut Engine, _entity: Entity, event: &UiEvent) {
        if event.kind == UiEventKind::Click {
            self.0.set(self.0.get() + 1);
        }
    }
}

#[test]
fn world_space_ui_renders_and_clicks_through_engine() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.ui_screen_size = Vec2::new(400.0, 300.0);

    let canvas = engine.scene.create_game_object("World Canvas");
    engine.scene.set_scale(canvas, Vec3::splat(0.01));
    {
        let obj = engine.scene.get_mut(canvas).unwrap();
        obj.add(Canvas::with_render_mode(CanvasRenderMode::WorldSpace));
        obj.add(RectTransform::center(Vec2::new(200.0, 100.0)));
    }
    let button = engine.scene.create_child(canvas, "Button").unwrap();
    {
        let obj = engine.scene.get_mut(button).unwrap();
        obj.add(RectTransform::center(Vec2::new(80.0, 40.0)));
        obj.add(Image::colored(Color::RED));
        obj.add(Button::new());
    }
    let clicks = Rc::new(Cell::new(0));
    assert!(engine.add_behaviour(button, ClickCounter(clicks.clone())));

    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        center.r > 0.6 && center.b < 0.3,
        "world-space button should render at screen center: {center:?}"
    );

    engine.input.set_mouse_position(Vec2::new(200.0, 150.0));
    engine.input.mouse_press(MouseButton::Left);
    engine.update(1.0 / 60.0);
    engine.input.mouse_release(MouseButton::Left);
    engine.update(1.0 / 60.0);
    assert_eq!(clicks.get(), 1, "world-space button click should dispatch");
}

fn click_engine_at(engine: &mut Engine, point: Vec2) {
    engine.input.set_mouse_position(point);
    engine.input.mouse_press(MouseButton::Left);
    engine.update(1.0 / 60.0);
    engine.input.mouse_release(MouseButton::Left);
    engine.update(1.0 / 60.0);
}

fn add_world_click_button(
    engine: &mut Engine,
    color: Color,
    sorting_order: i32,
) -> (Entity, Rc<Cell<u32>>) {
    let canvas = engine.scene.create_game_object("World Canvas");
    engine.scene.set_scale(canvas, Vec3::splat(0.01));
    {
        let obj = engine.scene.get_mut(canvas).unwrap();
        let mut c = Canvas::with_render_mode(CanvasRenderMode::WorldSpace);
        c.sorting_order = sorting_order;
        obj.add(c);
        obj.add(RectTransform::center(Vec2::new(200.0, 100.0)));
    }
    let button = engine.scene.create_child(canvas, "Button").unwrap();
    {
        let obj = engine.scene.get_mut(button).unwrap();
        obj.add(RectTransform::center(Vec2::new(160.0, 80.0)));
        obj.add(Image::colored(color));
        obj.add(Button::new());
    }
    let clicks = Rc::new(Cell::new(0));
    assert!(engine.add_behaviour(button, ClickCounter(clicks.clone())));
    (button, clicks)
}

#[test]
fn hidden_world_space_button_behind_opaque_and_transparent_geometry_does_not_take_click() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let blocker = engine.create_primitive(Primitive::Cube, "Blocker");
    engine.scene.set_scale(blocker, Vec3::splat(0.6));
    let (button, clicks) = add_world_click_button(&mut engine, Color::RED, 0);
    let canvas = engine.scene.parent(button).unwrap();
    engine.scene.set_position(canvas, Vec3::new(0.0, 0.0, 1.0));

    // The cube hides the button center, so a click there must not reach the button.
    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(clicks.get(), 0, "hidden center must not click the button");

    // The button edge outside the cube silhouette stays clickable.
    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(226.0, 150.0));
    assert_eq!(clicks.get(), 1, "visible button edge must click");

    // A transparent blocker must also occlude picking.
    {
        let mr = engine
            .scene
            .get_mut(blocker)
            .unwrap()
            .get_mut::<MeshRenderer>()
            .unwrap();
        mr.materials[0] = Material::phong(Color::new(0.2, 0.4, 0.8, 0.5));
        assert!(mr.materials[0].is_transparent());
    }
    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(clicks.get(), 1, "transparent mesh must occlude picking");

    // In front of the blocker the same button is visible and clickable again.
    engine.scene.set_position(canvas, Vec3::new(0.0, 0.0, -2.0));
    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(clicks.get(), 2, "button in front of the blocker must click");
}

#[test]
fn hidden_camera_space_button_behind_cube_does_not_take_click() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine
        .scene
        .get_mut(camera)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .far_clip_plane = 12.0;
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let blocker = engine.create_primitive(Primitive::Cube, "Blocker");
    engine.scene.set_scale(blocker, Vec3::splat(0.6));

    let canvas = engine.scene.create_game_object("Camera Canvas");
    engine.scene.get_mut(canvas).unwrap().add(
        Canvas::with_render_mode(CanvasRenderMode::ScreenSpaceCamera).with_plane_distance(10.0),
    );
    let button = engine.scene.create_child(canvas, "Button").unwrap();
    {
        let obj = engine.scene.get_mut(button).unwrap();
        obj.add(RectTransform::center(Vec2::new(160.0, 80.0)));
        obj.add(Image::colored(Color::RED));
        obj.add(Button::new());
    }
    let clicks = Rc::new(Cell::new(0));
    assert!(engine.add_behaviour(button, ClickCounter(clicks.clone())));

    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(
        clicks.get(),
        0,
        "camera-space button behind cube must not click"
    );
    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(250.0, 150.0));
    assert_eq!(clicks.get(), 1, "visible camera-space edge must click");

    // Moving the plane in front of the cube makes the center clickable.
    engine
        .scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .plane_distance = 2.0;
    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(clicks.get(), 2, "camera-plane in front of cube must click");
}

#[test]
fn tilemap_occludes_ui_picking_and_rendering() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let (button, clicks) = add_world_click_button(&mut engine, Color::RED, 0);
    let canvas = engine.scene.parent(button).unwrap();
    engine.scene.set_position(canvas, Vec3::new(0.0, 0.0, 1.0));

    let map = engine.scene.create_game_object("Tilemap");
    engine.scene.set_position(map, Vec3::new(0.0, 0.0, 0.5));
    {
        let mut tm = Tilemap::with_cell_size(2.0);
        for x in -1..=0 {
            for y in -1..=0 {
                tm.set_tile((x, y), Tile::colored(Color::BLUE));
            }
        }
        let obj = engine.scene.get_mut(map).unwrap();
        obj.add(tm);
        obj.add(TilemapRenderer::default());
    }

    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        center.b > 0.6 && center.r < 0.3,
        "tilemap must draw over the button behind it: {center:?}"
    );
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(clicks.get(), 0, "tile covered by tilemap must not click");

    // A tilemap behind the canvas does not hide or block the button.
    engine.scene.set_position(map, Vec3::new(0.0, 0.0, 2.0));
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        center.r > 0.6 && center.b < 0.3,
        "button in front of tilemap must draw: {center:?}"
    );
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(clicks.get(), 1, "button in front of tilemap must click");
}

#[test]
fn overlapping_world_space_canvases_render_and_pick_the_nearest_surface() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let (near_button, near_clicks) = add_world_click_button(&mut engine, Color::RED, 0);
    let near_canvas = engine.scene.parent(near_button).unwrap();
    engine
        .scene
        .set_position(near_canvas, Vec3::new(0.0, 0.0, 0.0));
    let (far_button, far_clicks) = add_world_click_button(&mut engine, Color::GREEN, 10);
    let far_canvas = engine.scene.parent(far_button).unwrap();
    engine
        .scene
        .set_position(far_canvas, Vec3::new(0.0, 0.0, 1.0));

    // The farther canvas has the higher sorting order, but depth must keep the nearer one on top.
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        center.r > 0.6 && center.g < 0.3,
        "nearer world canvas must draw over the farther one: {center:?}"
    );
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(
        near_clicks.get(),
        1,
        "nearest world canvas must take the click"
    );
    assert_eq!(
        far_clicks.get(),
        0,
        "farther world canvas must not take the click"
    );
}

#[test]
fn long_range_overlapping_world_canvases_compare_depth() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let (near_button, near_clicks) = add_world_click_button(&mut engine, Color::RED, 0);
    let near_canvas = engine.scene.parent(near_button).unwrap();
    engine.scene.set_scale(near_canvas, Vec3::splat(0.05));
    engine
        .scene
        .set_position(near_canvas, Vec3::new(0.0, 0.0, 55.0));
    let (far_button, far_clicks) = add_world_click_button(&mut engine, Color::GREEN, 10);
    let far_canvas = engine.scene.parent(far_button).unwrap();
    engine.scene.set_scale(far_canvas, Vec3::splat(0.05));
    engine
        .scene
        .set_position(far_canvas, Vec3::new(0.0, 0.0, 56.0));

    // At about 60 units a one-unit depth gap is below 1e-4 NDC, but the range-aware test
    // must still keep the nearer canvas on top.
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        center.r > 0.6 && center.g < 0.3,
        "nearer distant world canvas must draw over the farther one: {center:?}"
    );
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(
        near_clicks.get(),
        1,
        "nearest distant world canvas must take the click"
    );
    assert_eq!(
        far_clicks.get(),
        0,
        "farther distant world canvas must not take the click"
    );
}

#[test]
fn switching_cameras_ignores_stale_depth_cache_until_next_render() {
    let mut engine = Engine::new();
    let camera_a = engine.create_camera();
    engine
        .scene
        .set_position(camera_a, Vec3::new(0.0, 0.0, -5.0));
    let camera_b = engine.scene.create_game_object("Camera B");
    engine
        .scene
        .set_position(camera_b, Vec3::new(0.0, 0.0, -5.0));
    engine
        .scene
        .get_mut(camera_b)
        .unwrap()
        .add(Camera::default());
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let blocker = engine.create_primitive(Primitive::Cube, "Blocker");
    engine.scene.set_scale(blocker, Vec3::splat(0.6));
    let (button, clicks) = add_world_click_button(&mut engine, Color::RED, 0);
    let canvas = engine.scene.parent(button).unwrap();
    engine.scene.set_position(canvas, Vec3::new(0.0, 0.0, 1.0));

    // Camera A renders the hidden button into its depth cache.
    engine.render(400, 300).unwrap();
    engine.primary_camera = Some(camera_b);
    engine.scene.set_active(blocker, false);

    // Without a new render, camera B must not reuse camera A's depth buffer.
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(
        clicks.get(),
        1,
        "camera switch must ignore the previous camera's cached depth"
    );
}

#[test]
fn screen_space_overlay_still_clicks_over_3d_geometry() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let blocker = engine.create_primitive(Primitive::Cube, "Blocker");
    engine.scene.set_scale(blocker, Vec3::splat(0.6));
    let canvas = engine.scene.create_game_object("Overlay");
    engine.scene.get_mut(canvas).unwrap().add(Canvas::new());
    let button = engine.scene.create_child(canvas, "Button").unwrap();
    {
        let obj = engine.scene.get_mut(button).unwrap();
        obj.add(RectTransform::center(Vec2::new(160.0, 80.0)));
        obj.add(Image::colored(Color::RED));
        obj.add(Button::new());
    }
    let clicks = Rc::new(Cell::new(0));
    assert!(engine.add_behaviour(button, ClickCounter(clicks.clone())));

    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(clicks.get(), 1, "overlay UI must ignore scene depth");
}

#[test]
fn engine_steps_trails_automatically() {
    let mut engine = Engine::new();
    let entity = engine.scene.create_game_object("Trail");
    let mut trail = runity::render::TrailRenderer::default();
    trail.time = 2.0;
    trail.min_vertex_distance = 0.5;
    engine.scene.get_mut(entity).unwrap().add(trail);

    engine.update(0.1);
    engine.scene.set_position(entity, Vec3::new(1.0, 0.0, 0.0));
    engine.update(0.1);
    let trail = engine
        .scene
        .get(entity)
        .unwrap()
        .get::<runity::render::TrailRenderer>()
        .unwrap();
    assert_eq!(
        trail.points.len(),
        2,
        "trail emits initial and moved samples"
    );
    assert!(
        trail.points[0].age > trail.points[1].age,
        "samples age each frame: {:?}",
        trail.points
    );
}

#[test]
fn engine_render_produces_image_and_requires_camera() {
    let mut engine = Engine::new();
    assert!(
        engine.render(64, 48).is_err(),
        "render without a camera must return an error"
    );

    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 1.2, 5.0));
    engine
        .scene
        .set_rotation(camera, Quat::from_euler(Vec3::new(-15.0, 180.0, 0.0)));
    let cube = engine.create_primitive(Primitive::Cube, "Cube");
    engine.scene.set_position(cube, Vec3::ZERO);
    engine
        .scene
        .set_rotation(cube, Quat::from_euler(Vec3::new(20.0, 35.0, 0.0)));
    engine.create_light();
    let image = engine.render(160, 100).unwrap();
    assert_eq!(image.width, 160);
    assert_eq!(image.height, 100);
    let dark = image.pixel(2, 2);
    let lit = image
        .pixels
        .iter()
        .filter(|c| c.r > 0.2 || c.g > 0.2 || c.b > 0.2)
        .count();
    let _ = dark;
    assert!(lit > 50, "cube should cover visible lit pixels, got {lit}");
    assert!(engine.last_render_stats.triangles_submitted > 0);

    // A particle billboard is composited in the transparent pass.
    let emitter = engine.scene.create_game_object("Sparks");
    engine.scene.set_position(emitter, Vec3::new(0.0, 1.0, 2.0));
    let mut ps = runity::particles::ParticleSystem::default();
    ps.play_on_awake = true;
    engine.scene.get_mut(emitter).unwrap().add(ps);
    engine.update(0.05);
    engine.update(0.05);
    let before = engine.last_render_stats.transparent_items;
    let _ = engine.render(160, 100).unwrap();
    assert!(
        engine.last_render_stats.transparent_items > before,
        "particles should be drawn"
    );
}

fn set_clear_camera(engine: &mut Engine, entity: Entity, color: Color, depth: i32) {
    engine.scene.set_position(entity, Vec3::new(0.0, 0.0, -5.0));
    let camera = engine
        .scene
        .get_mut(entity)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap();
    camera.background_mode = BackgroundMode::SolidColor;
    camera.clear_color = color;
    camera.depth = depth;
}

#[test]
fn engine_renders_multiple_cameras_in_depth_order_and_viewports() {
    let mut engine = Engine::new();
    let cam_a = engine.create_camera();
    let cam_b = engine.scene.create_game_object("Second Camera");
    engine.scene.get_mut(cam_b).unwrap().add(Camera::default());
    let is_red = |c: Color| c.r > 0.65 && c.g < 0.25 && c.b < 0.25;
    let is_blue = |c: Color| c.b > 0.65 && c.r < 0.25 && c.g < 0.25;

    // cam_a is created first and is primary, but cam_b has the lower depth. Red (cam_a) must
    // draw last because depth order, not creation order, decides which camera is on top.
    set_clear_camera(&mut engine, cam_a, Color::RED, 10);
    set_clear_camera(&mut engine, cam_b, Color::BLUE, 0);
    assert_eq!(engine.render_cameras(), vec![cam_b, cam_a]);
    let image = engine.render(120, 80).unwrap();
    let center = image.pixel(60, 40);
    assert!(
        is_red(center),
        "higher-depth red camera must draw on top: {center:?}"
    );

    // Flip depths: blue now draws on top.
    set_clear_camera(&mut engine, cam_a, Color::RED, -5);
    set_clear_camera(&mut engine, cam_b, Color::BLUE, 0);
    assert_eq!(engine.render_cameras(), vec![cam_a, cam_b]);
    let image = engine.render(120, 80).unwrap();
    let center = image.pixel(60, 40);
    assert!(
        is_blue(center),
        "higher-depth blue camera must draw on top: {center:?}"
    );

    // Partial viewport: the higher-depth camera replaces only its own top-left quadrant, so the
    // lower-depth full-screen red camera remains visible elsewhere.
    set_clear_camera(&mut engine, cam_a, Color::RED, 0);
    set_clear_camera(&mut engine, cam_b, Color::BLUE, 5);
    engine
        .scene
        .get_mut(cam_b)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .viewport = Rect::new(0.0, 0.0, 0.5, 0.5);
    let image = engine.render(120, 80).unwrap();
    assert!(
        is_blue(image.pixel(10, 10)),
        "blue camera viewport should cover top-left: {:?}",
        image.pixel(10, 10)
    );
    assert!(
        is_red(image.pixel(110, 70)),
        "red camera should remain visible outside the blue viewport: {:?}",
        image.pixel(110, 70)
    );
    assert!(
        is_red(image.pixel(10, 70)),
        "lower-left is outside the top-left quadrant: {:?}",
        image.pixel(10, 70)
    );
}

#[test]
fn world_space_ui_is_occluded_by_closer_3d_geometry() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let blocker = engine.create_primitive(Primitive::Cube, "Blocker");
    engine.scene.set_scale(blocker, Vec3::splat(0.6));

    let canvas = engine.scene.create_game_object("World Canvas");
    engine.scene.set_scale(canvas, Vec3::splat(0.01));
    {
        let obj = engine.scene.get_mut(canvas).unwrap();
        obj.add(Canvas::with_render_mode(CanvasRenderMode::WorldSpace));
        obj.add(RectTransform::center(Vec2::new(200.0, 100.0)));
    }
    let button = engine.scene.create_child(canvas, "Button").unwrap();
    {
        let obj = engine.scene.get_mut(button).unwrap();
        obj.add(RectTransform::center(Vec2::new(160.0, 80.0)));
        obj.add(Image::colored(Color::RED));
    }
    let is_red = |c: Color| c.r > 0.65 && c.g < 0.25 && c.b < 0.25;

    // Put the canvas behind the cube (camera at z=-5, cube front near z=-0.3, canvas at z=1).
    engine.scene.set_position(canvas, Vec3::new(0.0, 0.0, 1.0));
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        !is_red(center),
        "world UI behind the cube must be hidden at screen center: {center:?}"
    );
    let edge = image.pixel(226, 150);
    assert!(
        is_red(edge),
        "the part of the button outside the cube silhouette must remain visible: {edge:?}"
    );

    // In front of the cube the same button draws over it at screen center.
    engine.scene.set_position(canvas, Vec3::new(0.0, 0.0, -2.0));
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        is_red(center),
        "world UI in front of the cube must draw at screen center: {center:?}"
    );
}

#[test]
fn screen_space_camera_canvas_honors_plane_distance_and_occlusion() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine
        .scene
        .get_mut(camera)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .far_clip_plane = 12.0;
    let blocker = engine.create_primitive(Primitive::Cube, "Blocker");
    engine.scene.set_scale(blocker, Vec3::splat(0.6));

    let canvas = engine.scene.create_game_object("Camera Canvas");
    {
        let obj = engine.scene.get_mut(canvas).unwrap();
        obj.add(
            Canvas::with_render_mode(CanvasRenderMode::ScreenSpaceCamera).with_plane_distance(10.0),
        );
    }
    let button = engine.scene.create_child(canvas, "Button").unwrap();
    {
        let obj = engine.scene.get_mut(button).unwrap();
        obj.add(RectTransform::center(Vec2::new(160.0, 80.0)));
        obj.add(Image::colored(Color::RED));
    }
    let is_red = |c: Color| c.r > 0.65 && c.g < 0.25 && c.b < 0.25;

    // Plane at 10 units is inside the far clip but behind the cube (cube is about 5 units away):
    // the cube occludes the center, while the button edge stays visible against the sky.
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        !is_red(center),
        "camera-space canvas behind the cube must be hidden at center: {center:?}"
    );
    let edge = image.pixel(250, 150);
    assert!(
        is_red(edge),
        "camera-space canvas must draw where no geometry is in front: {edge:?}"
    );

    // Plane at 2 units moves in front of the cube and draws over it.
    engine
        .scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .plane_distance = 2.0;
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        is_red(center),
        "camera-space canvas in front of the cube must draw at center: {center:?}"
    );

    // Plane beyond the far clip is hidden everywhere.
    engine
        .scene
        .get_mut(canvas)
        .unwrap()
        .get_mut::<Canvas>()
        .unwrap()
        .plane_distance = 20.0;
    let image = engine.render(400, 300).unwrap();
    assert!(
        !is_red(image.pixel(200, 150)) && !is_red(image.pixel(250, 150)),
        "camera-space canvas beyond the far plane must not draw"
    );
}

#[test]
fn screen_space_overlay_draws_once_after_all_cameras() {
    let mut engine = Engine::new();
    let cam_a = engine.create_camera();
    let cam_b = engine.scene.create_game_object("Second Camera");
    engine.scene.get_mut(cam_b).unwrap().add(Camera::default());
    set_clear_camera(&mut engine, cam_a, Color::RED, 0);
    set_clear_camera(&mut engine, cam_b, Color::BLUE, 10);
    engine.ui_screen_size = Vec2::new(400.0, 300.0);

    let canvas = engine.scene.create_game_object("Overlay");
    engine.scene.get_mut(canvas).unwrap().add(Canvas::new());
    let fill = engine.scene.create_child(canvas, "Fill").unwrap();
    {
        let obj = engine.scene.get_mut(fill).unwrap();
        obj.add(RectTransform::center(Vec2::new(800.0, 600.0)));
        obj.add(Image::colored(Color::GREEN));
    }

    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        center.g > 0.65 && center.r < 0.25 && center.b < 0.25,
        "overlay canvas must draw above every camera: {center:?}"
    );
    assert_eq!(
        engine.last_render_stats.ui_elements, 1,
        "overlay UI is drawn once, not once per camera"
    );
}

#[test]
fn ecs_stages_run_in_engine_order_with_ecs_time_resource() {
    let mut engine = Engine::new();
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let script_entity = engine.scene.create_game_object("Script");
    assert!(engine.add_behaviour(script_entity, Recorder::new("S", &log)));
    let samples: Rc<RefCell<Vec<(&'static str, EcsTime)>>> = Rc::new(RefCell::new(Vec::new()));
    for (stage, name, label) in [
        (STAGE_INIT, "init", "init"),
        (STAGE_UPDATE, "update_a", "update_a"),
        (STAGE_UPDATE, "update_b", "update_b"),
        (STAGE_FIXED_UPDATE, "fixed", "fixed"),
        (STAGE_LATE_UPDATE, "late", "late"),
    ] {
        let log = Rc::clone(&log);
        let samples = Rc::clone(&samples);
        engine.ecs.add_named_system(stage, name, move |world| {
            log.borrow_mut().push(format!("ecs:{label}"));
            let time = world.resource::<EcsTime>().copied().unwrap_or_default();
            samples.borrow_mut().push((label, time));
        });
    }

    engine.update(0.04);
    assert_eq!(
        *log.borrow(),
        vec![
            "S:awake",
            "S:enable",
            "S:start",
            "ecs:init",
            "S:update",
            "ecs:update_a",
            "ecs:update_b",
            "S:fixed",
            "ecs:fixed",
            "S:fixed",
            "ecs:fixed",
            "S:late",
            "ecs:late"
        ]
    );
    {
        let s = samples.borrow();
        assert_eq!(s.len(), 6);
        assert_eq!(s[0].0, "init");
        assert_eq!(s[0].1.delta_time, 0.04);
        assert_eq!(s[0].1.frame_delta_time, 0.04);
        assert_eq!(s[0].1.time, 0.04);
        assert_eq!(s[0].1.fixed_delta_time, 0.02);
        assert_eq!(s[0].1.fixed_time, 0.0);
        assert_eq!(s[1].0, "update_a");
        assert_eq!(s[1].1.delta_time, 0.04);
        assert_eq!(s[2].0, "update_b");
        assert_eq!(s[2].1.frame_delta_time, 0.04);
        assert_eq!(s[3].0, "fixed");
        assert_eq!(s[3].1.delta_time, 0.02);
        assert_eq!(s[3].1.frame_delta_time, 0.04);
        assert_eq!(s[3].1.fixed_time, 0.02);
        assert_eq!(s[4].0, "fixed");
        assert_eq!(s[4].1.delta_time, 0.02);
        assert_eq!(s[4].1.fixed_time, 0.04);
        assert_eq!(s[5].0, "late");
        assert_eq!(s[5].1.delta_time, 0.04);
        assert_eq!(s[5].1.time, 0.04);
    }

    // Init runs once; a short frame runs no fixed step; Update order and time stay consistent.
    log.borrow_mut().clear();
    engine.update(0.01);
    assert_eq!(
        *log.borrow(),
        vec![
            "S:update",
            "ecs:update_a",
            "ecs:update_b",
            "S:late",
            "ecs:late"
        ]
    );
    {
        let s = samples.borrow();
        assert_eq!(s.len(), 9);
        assert_eq!(s[6].0, "update_a");
        assert_eq!(s[6].1.delta_time, 0.01);
        assert!((s[6].1.time - 0.05).abs() < 1e-5);
        assert_eq!(s[7].0, "update_b");
        assert_eq!(s[8].0, "late");
        assert_eq!(s[8].1.delta_time, 0.01);
        assert_eq!(s[8].1.fixed_time, 0.04);
    }

    // The next frame crosses one fixed boundary and runs FixedUpdate once before LateUpdate.
    log.borrow_mut().clear();
    engine.update(0.02);
    assert_eq!(
        *log.borrow(),
        vec![
            "S:update",
            "ecs:update_a",
            "ecs:update_b",
            "S:fixed",
            "ecs:fixed",
            "S:late",
            "ecs:late"
        ]
    );
    let s = samples.borrow();
    assert_eq!(s.len(), 13);
    assert_eq!(s[9].0, "update_a");
    assert_eq!(s[10].0, "update_b");
    assert_eq!(s[11].0, "fixed");
    assert_eq!(s[11].1.delta_time, 0.02);
    assert_eq!(s[11].1.fixed_time, 0.06);
    assert_eq!(s[12].0, "late");
    assert!((s[12].1.time - 0.07).abs() < 1e-5);
}

#[test]
fn ecs_transform_bridge_drives_scene_and_rendering() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -5.0));
    engine.scene.look_at(camera, Vec3::ZERO, Vec3::UP);
    let cube = engine.create_primitive(Primitive::Cube, "Bridge Cube");
    assert_eq!(engine.scene.local_position(cube), Vec3::ZERO);
    let ecs = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs, cube));
    assert_eq!(engine.ecs_scene_entity(ecs), Some(cube));
    assert_eq!(engine.scene_ecs_entity(cube), Some(ecs));
    assert_eq!(
        engine.ecs.get::<SceneLink>(ecs),
        Some(&SceneLink { entity: cube })
    );
    assert!(engine.ecs_scene_mut(ecs).unwrap().has::<MeshRenderer>());
    assert!(engine.ecs.get::<Transform>(ecs).is_some());
    assert!(!engine.link_ecs_entity(EcsEntity::new(99, 1), cube));
    assert!(!engine.link_ecs_entity(ecs, 9999));

    let before = engine.render(64, 64).unwrap();
    assert!(
        engine.last_render_stats.visible_objects >= 1
            && engine.last_render_stats.triangles_rasterized > 0,
        "linked scene object must render: {:?}",
        engine.last_render_stats
    );

    // Scene changes copy into the linked ECS Transform.
    engine
        .scene
        .set_local_position(cube, Vec3::new(2.0, 3.0, 0.0));
    engine.scene.set_local_scale(cube, Vec3::splat(2.0));
    engine.sync_scene_to_ecs();
    let transform = engine.ecs.get::<Transform>(ecs).cloned().unwrap();
    assert_eq!(transform.local_position, Vec3::new(2.0, 3.0, 0.0));
    assert_eq!(transform.local_scale, Vec3::splat(2.0));

    // ECS changes copy into the scene object, preserving the rest of the local pose.
    {
        let transform = engine.ecs.get_mut::<Transform>(ecs).unwrap();
        transform.local_position = Vec3::new(-1.0, 0.5, 0.0);
        transform.local_rotation = Quat::from_euler(Vec3::new(0.0, 35.0, 0.0));
    }
    engine.sync_ecs_to_scene();
    assert_eq!(engine.scene.local_position(cube), Vec3::new(-1.0, 0.5, 0.0));
    assert_eq!(engine.scene.local_scale(cube), Vec3::splat(2.0));
    let expected_rotation = Quat::from_euler(Vec3::new(0.0, 35.0, 0.0)).normalized();
    assert!(
        engine
            .scene
            .local_rotation(cube)
            .dot(expected_rotation)
            .abs()
            > 0.999
    );

    // An Update system moves the linked entity, and rendering follows the scene object.
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "mover", move |world| {
            world.for_each_mut::<Transform>(|entity, transform| {
                if entity == ecs {
                    transform.local_position.x += 15.0;
                }
            });
        });
    engine.update(0.01);
    assert_eq!(engine.scene.local_position(cube).x, 14.0);
    let after = engine.render(64, 64).unwrap();
    assert_eq!(
        engine.last_render_stats.triangles_rasterized, 0,
        "object moved out of view must not rasterize: {:?}",
        engine.last_render_stats
    );
    assert_ne!(before.pixels, after.pixels);

    // Removing SceneLink unlinks without destroying either side.
    assert!(engine.ecs.remove::<SceneLink>(ecs).is_some());
    engine.sync_ecs_to_scene();
    assert!(engine.scene.contains(cube));
    assert!(engine.ecs.exists(ecs));
    assert_eq!(engine.ecs_scene_entity(ecs), None);
    assert_eq!(engine.scene_ecs_entity(cube), None);
}

#[test]
fn ecs_bridge_syncs_physics_pose_back_to_ecs() {
    let mut engine = Engine::new();
    let ground = engine.create_primitive(Primitive::Plane, "Ground");
    engine.scene.get_mut(ground).unwrap().add(Collider::plane());

    let cube = engine.create_primitive(Primitive::Cube, "Falling Cube");
    engine
        .scene
        .set_local_position(cube, Vec3::new(1.0, 4.0, 0.0));
    {
        let object = engine.scene.get_mut(cube).unwrap();
        object.add(Rigidbody::dynamic(1.0));
        object.add(Collider::box_collider(Vec3::ONE));
    }
    let ecs = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs, cube));
    assert_eq!(
        engine.ecs.get::<Transform>(ecs).unwrap().local_position,
        Vec3::new(1.0, 4.0, 0.0)
    );

    engine.run_for(1.2, 1.0 / 60.0);
    let scene_pos = engine.scene.local_position(cube);
    let ecs_pos = engine.ecs.get::<Transform>(ecs).unwrap().local_position;
    assert!(
        scene_pos.y < 1.0,
        "cube must fall near the ground: {scene_pos:?}"
    );
    assert!(
        scene_pos.y > 0.3,
        "cube must rest on the ground: {scene_pos:?}"
    );
    assert!((scene_pos.x - 1.0).abs() < 1e-3, "{scene_pos:?}");
    assert!((ecs_pos.x - scene_pos.x).abs() < 1e-4);
    assert!((ecs_pos.y - scene_pos.y).abs() < 1e-4);
    assert!((ecs_pos.z - scene_pos.z).abs() < 1e-4);

    // Moving the ECS Transform moves the physics body; physics then steps from the new pose.
    engine.ecs.get_mut::<Transform>(ecs).unwrap().local_position = Vec3::new(2.5, 3.0, 0.0);
    engine.sync_ecs_to_scene();
    assert_eq!(engine.scene.local_position(cube), Vec3::new(2.5, 3.0, 0.0));
    engine.run_for(0.4, 1.0 / 60.0);
    let ecs_pos = engine.ecs.get::<Transform>(ecs).unwrap().local_position;
    assert!(
        ecs_pos.x > 2.0,
        "physics keeps the ECS-placed x: {ecs_pos:?}"
    );
    assert!(
        ecs_pos.y < 3.0,
        "physics continues to fall from the ECS pose: {ecs_pos:?}"
    );
    let scene_pos = engine.scene.local_position(cube);
    assert!((ecs_pos.x - scene_pos.x).abs() < 1e-4);
    assert!((ecs_pos.y - scene_pos.y).abs() < 1e-4);
}

#[test]
fn ecs_bridge_cleans_up_despawns_and_scene_destruction() {
    let mut engine = Engine::new();

    // spawn_ecs_object creates both sides and links them.
    let ecs_a = engine.spawn_ecs_object("A");
    let scene_a = engine.ecs_scene_entity(ecs_a).expect("linked scene object");
    assert!(engine.scene.contains(scene_a));
    assert_eq!(engine.scene_ecs_entity(scene_a), Some(ecs_a));

    // Raw ECS despawn destroys the linked scene object on sync.
    assert!(engine.ecs.despawn(ecs_a));
    engine.sync_ecs_to_scene();
    assert!(!engine.scene.contains(scene_a));
    assert_eq!(engine.ecs_scene_entity(ecs_a), None);

    // Engine scene destruction despawns the linked ECS entity immediately.
    let ecs_b = engine.spawn_ecs_object("B");
    let scene_b = engine.ecs_scene_entity(ecs_b).unwrap();
    engine.destroy_immediate(scene_b);
    assert!(!engine.ecs.exists(ecs_b));
    assert_eq!(engine.scene_ecs_entity(scene_b), None);

    // Raw Scene::destroy is reconciled on the next sync_scene_to_ecs.
    let ecs_f = engine.spawn_ecs_object("F");
    let scene_f = engine.ecs_scene_entity(ecs_f).unwrap();
    assert!(engine.scene.destroy(scene_f));
    engine.sync_scene_to_ecs();
    assert!(!engine.ecs.exists(ecs_f));

    // Deferred Engine::destroy also despawns the linked ECS entity at frame end.
    let ecs_c = engine.spawn_ecs_object("C");
    let scene_c = engine.ecs_scene_entity(ecs_c).unwrap();
    engine.destroy(scene_c);
    engine.update(0.01);
    assert!(!engine.scene.contains(scene_c));
    assert!(!engine.ecs.exists(ecs_c));

    // An ECS system can despawn a linked entity; the bridge removes the scene object.
    let ecs_d = engine.spawn_ecs_object("D");
    let scene_d = engine.ecs_scene_entity(ecs_d).unwrap();
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "despawner", move |world| {
            world.despawn(ecs_d);
        });
    engine.update(0.01);
    assert!(!engine.ecs.exists(ecs_d));
    assert!(!engine.scene.contains(scene_d));

    // despawn_ecs_object destroys both sides and rejects stale handles.
    let ecs_e = engine.spawn_ecs_object("E");
    let scene_e = engine.ecs_scene_entity(ecs_e).unwrap();
    assert!(engine.despawn_ecs_object(ecs_e));
    assert!(!engine.scene.contains(scene_e));
    assert!(!engine.ecs.exists(ecs_e));
    assert!(!engine.despawn_ecs_object(ecs_e));

    // Removing SceneLink before destroying the scene object unlinks without despawning ECS.
    let ecs_u = engine.spawn_ecs_object("Unlinked");
    let scene_u = engine.ecs_scene_entity(ecs_u).unwrap();
    assert!(engine.ecs.remove::<SceneLink>(ecs_u).is_some());
    engine.destroy_immediate(scene_u);
    assert!(!engine.scene.contains(scene_u));
    assert!(
        engine.ecs.exists(ecs_u),
        "removed SceneLink must prevent ECS despawn on scene destroy"
    );
    engine.sync_scene_to_ecs();
    assert!(engine.ecs.exists(ecs_u));
}

#[test]
fn ecs_system_commands_spawn_linked_objects_after_stage() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    engine.scene.set_position(camera, Vec3::new(0.0, 0.0, -4.0));
    engine.scene.look_at(camera, Vec3::ZERO, Vec3::UP);
    let _light = engine.create_light();

    let spawned: Rc<Cell<Option<EcsEntity>>> = Rc::new(Cell::new(None));
    let slot = Rc::clone(&spawned);
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "spawner", move |world| {
            if slot.get().is_some() {
                return;
            }
            let ecs_entity = world.spawn();
            world.insert(
                ecs_entity,
                Transform::with_position(Vec3::new(0.0, 0.0, 0.0)),
            );
            slot.set(Some(ecs_entity));
            let commands = world
                .resource_mut::<SceneCommands>()
                .expect("engine inserts SceneCommands");
            commands.spawn(ecs_entity, "Spawned Cube", |engine, scene_entity| {
                let object = engine.scene.get_mut(scene_entity).unwrap();
                let (filter, renderer) = MeshRenderer::from_mesh(Mesh::cube(), Material::default());
                object.add(filter);
                object.add(renderer);
                object.add(Rigidbody::dynamic(1.0));
                object.add(Collider::box_collider(Vec3::ONE));
            });
            assert_eq!(commands.len(), 1);
        });

    engine.update(0.01);
    let ecs = spawned.get().expect("system must spawn an ECS entity");
    let scene_entity = engine
        .ecs_scene_entity(ecs)
        .expect("command must create and link a scene object");
    assert_eq!(engine.scene.local_position(scene_entity), Vec3::ZERO);
    let object = engine.scene.get(scene_entity).unwrap();
    assert!(object.has::<MeshRenderer>());
    assert!(object.has::<Rigidbody>());
    assert!(object.has::<Collider>());
    assert_eq!(engine.scene_ecs_entity(scene_entity), Some(ecs));
    assert!(engine.ecs.resource::<SceneCommands>().unwrap().is_empty());

    // The command-spawned object renders on the next frame.
    let _ = engine.render(64, 64).unwrap();
    assert!(
        engine.last_render_stats.triangles_rasterized > 0,
        "command-spawned object must render: {:?}",
        engine.last_render_stats
    );

    // The spawner runs again but queues no second object.
    engine.update(0.01);
    assert_eq!(engine.ecs.alive_count(), 1);
    assert_eq!(engine.scene.object_count(), 3);
}

#[test]
fn ecs_clear_unlinks_scene_objects_and_reruns_init() {
    let mut engine = Engine::new();
    let ecs = engine.spawn_ecs_object("Linked");
    let scene_entity = engine.ecs_scene_entity(ecs).unwrap();
    engine.ecs.clear();
    assert_eq!(engine.ecs_scene_entity(ecs), None);
    assert_eq!(engine.scene_ecs_entity(scene_entity), None);

    let inits = Rc::new(Cell::new(0u32));
    let init_counter = Rc::clone(&inits);
    engine.ecs.add_named_system(STAGE_INIT, "init", move |_| {
        init_counter.set(init_counter.get() + 1);
    });
    engine.update(0.01);
    assert!(
        engine.scene.contains(scene_entity),
        "clearing ECS must unlink without destroying scene objects"
    );
    assert_eq!(inits.get(), 1, "Init must run again after EcsWorld::clear");
    assert!(
        engine.ecs.resource::<SceneCommands>().is_some(),
        "engine restores the SceneCommands resource"
    );
    assert!(
        engine.ecs.resource::<AnimationCommands>().is_some(),
        "engine restores the AnimationCommands resource"
    );
    assert!(
        engine.ecs.resource::<AudioCommands>().is_some(),
        "engine restores the AudioCommands resource"
    );
    engine.update(0.01);
    assert_eq!(inits.get(), 1, "Init still runs only once after the reset");
    assert_eq!(engine.scene.object_count(), 1);
}

#[test]
fn ecs_bridge_spawns_and_relinks_cleanly() {
    let mut engine = Engine::new();
    let first = engine.create_primitive(Primitive::Cube, "First");
    let second = engine.create_primitive(Primitive::Cube, "Second");
    engine
        .scene
        .set_local_position(first, Vec3::new(1.0, 0.0, 0.0));
    engine
        .scene
        .set_local_position(second, Vec3::new(2.0, 0.0, 0.0));
    let ecs = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs, first));
    assert_eq!(
        engine.ecs.get::<Transform>(ecs).unwrap().local_position,
        Vec3::new(1.0, 0.0, 0.0)
    );

    // Relinking the ECS entity leaves the old scene object alive and copies the new pose.
    assert!(engine.link_ecs_entity(ecs, second));
    assert!(engine.scene.contains(first));
    assert_eq!(engine.ecs_scene_entity(ecs), Some(second));
    assert_eq!(engine.scene_ecs_entity(first), None);
    assert_eq!(
        engine.ecs.get::<Transform>(ecs).unwrap().local_position,
        Vec3::new(2.0, 0.0, 0.0)
    );

    // Linking a second ECS entity to the same scene object unlinks the first without despawning it.
    let other = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(other, second));
    assert!(engine.ecs.exists(ecs));
    assert!(engine.ecs.get::<SceneLink>(ecs).is_none());
    assert_eq!(engine.ecs_scene_entity(ecs), None);
    assert_eq!(engine.ecs_scene_entity(other), Some(second));
    assert_eq!(engine.scene_ecs_entity(second), Some(other));

    // A system-spawned plain ECS entity is untouched by the scene bridge and coexists with links.
    engine.ecs.add_named_system(STAGE_UPDATE, "spawn", |world| {
        let spawned = world.spawn();
        world.insert(spawned, Transform::default());
    });
    engine.update(0.01);
    assert_eq!(engine.ecs.alive_count(), 3);
    assert_eq!(engine.scene.object_count(), 2);
    assert_eq!(engine.ecs_scene_entity(other), Some(second));
}

fn engine_test_move_clip(name: &str, distance: f32, duration: f32, looped: bool) -> AnimationClip {
    let mut clip = AnimationClip::new(name).with_looped(looped);
    clip.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(duration, Vec3::new(distance, 0.0, 0.0)),
        ],
    ));
    clip
}

#[test]
fn engine_drives_clip_animators_and_ecs_commands_control_them() {
    let mut engine = Engine::new();

    // A scene animator with no ECS link still steps during Engine::update.
    let direct = engine.scene.create_game_object("Direct");
    engine
        .scene
        .get_mut(direct)
        .unwrap()
        .add(Animator::from_clip(engine_test_move_clip(
            "Walk", 10.0, 1.0, true,
        )));

    // A linked object's Animator is controlled by ECS systems through AnimationCommands.
    let controlled = engine.scene.create_game_object("Controlled");
    let mut animator = Animator::from_clip(engine_test_move_clip("Idle", 0.0, 1.0, true));
    animator.add_clip_named("Run", engine_test_move_clip("Run", 20.0, 1.0, true));
    engine.scene.get_mut(controlled).unwrap().add(animator);
    let ecs = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs, controlled));

    let issued = Rc::new(Cell::new(false));
    let issued_flag = Rc::clone(&issued);
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "control_animator", move |world| {
            if issued_flag.get() {
                return;
            }
            issued_flag.set(true);
            let commands = world
                .resource_mut::<AnimationCommands>()
                .expect("engine inserts AnimationCommands");
            commands.crossfade(ecs, "Run", 0.5);
            commands.play(ecs, "MissingClip");
            commands.set_speed(ecs, 2.0);
            commands.stop(EcsEntity::new(999, 1));
            assert_eq!(commands.len(), 4);
        });
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "stop_later", move |world| {
            let time = world
                .resource::<EcsTime>()
                .map(|time| time.time)
                .unwrap_or(0.0);
            if time >= 0.35 {
                if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                    commands.stop(ecs);
                }
            }
        });

    // First frame: commands apply before animation steps. Speed 2 advances 0.2 s in 0.1 s;
    // the crossfade is 0.2/0.5 = 40% blended, so Run (x=4) blends with Idle (x=0) to x=1.6.
    engine.update(0.1);
    {
        let animator = engine
            .scene
            .get(controlled)
            .unwrap()
            .get::<Animator>()
            .unwrap();
        assert_eq!(animator.current_clip(), Some("Run"));
        assert!(animator.is_clip_crossfading());
        assert!((animator.current_clip_time() - 0.2).abs() < 1e-4);
        assert_eq!(animator.speed, 2.0);
        assert!((engine.scene.local_position(controlled).x - 1.6).abs() < 1e-3);
        assert!(
            (engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 1.6).abs() < 1e-3,
            "animated pose flows back to the linked ECS Transform"
        );
        let direct_animator = engine.scene.get(direct).unwrap().get::<Animator>().unwrap();
        assert_eq!(direct_animator.current_clip(), Some("Walk"));
        assert!((direct_animator.current_clip_time() - 0.1).abs() < 1e-4);
        assert!((engine.scene.local_position(direct).x - 1.0).abs() < 1e-3);
    }
    assert!(engine
        .ecs
        .resource::<AnimationCommands>()
        .unwrap()
        .is_empty());

    // Second frame: the crossfade finishes and Run reaches 0.6 s -> x=12. Direct reaches 0.3 s.
    engine.update(0.2);
    {
        let animator = engine
            .scene
            .get(controlled)
            .unwrap()
            .get::<Animator>()
            .unwrap();
        assert_eq!(animator.current_clip(), Some("Run"));
        assert!(!animator.is_clip_crossfading());
        assert!((animator.current_clip_time() - 0.6).abs() < 1e-4);
        assert!((engine.scene.local_position(controlled).x - 12.0).abs() < 1e-3);
        assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 12.0).abs() < 1e-3);
        let direct_animator = engine.scene.get(direct).unwrap().get::<Animator>().unwrap();
        assert!((direct_animator.current_clip_time() - 0.3).abs() < 1e-4);
        assert!((engine.scene.local_position(direct).x - 3.0).abs() < 1e-3);
    }

    // Third frame: time passes 0.35 s, so the ECS stop command clears direct clip playback.
    engine.update(0.1);
    {
        let animator = engine
            .scene
            .get(controlled)
            .unwrap()
            .get::<Animator>()
            .unwrap();
        assert_eq!(animator.current_clip(), None);
        assert_eq!(animator.start_clip, None);
        assert!(!animator.is_clip_crossfading());
        assert!((engine.scene.local_position(controlled).x - 12.0).abs() < 1e-3);
        let direct_animator = engine.scene.get(direct).unwrap().get::<Animator>().unwrap();
        assert!((direct_animator.current_clip_time() - 0.4).abs() < 1e-4);
        assert!((engine.scene.local_position(direct).x - 4.0).abs() < 1e-3);
    }
    assert!(issued.get());
}

#[test]
fn ecs_animation_play_command_starts_a_linked_clip() {
    let mut engine = Engine::new();
    let object = engine.scene.create_game_object("Controlled");
    let mut animator = Animator::from_clip(engine_test_move_clip("Idle", 0.0, 1.0, true));
    animator.add_clip_named("Wave", engine_test_move_clip("Wave", 10.0, 1.0, true));
    engine.scene.get_mut(object).unwrap().add(animator);
    let ecs = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs, object));

    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "play_clip", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.play(ecs, "Wave");
            }
        });
    engine.update(0.25);

    let animator = engine.scene.get(object).unwrap().get::<Animator>().unwrap();
    assert_eq!(animator.current_clip(), Some("Wave"));
    assert!((animator.current_clip_time() - 0.25).abs() < 1e-4);
    assert!((engine.scene.local_position(object).x - 2.5).abs() < 1e-3);
    assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 2.5).abs() < 1e-3);
}

#[test]
fn ecs_animation_commands_drive_layers_and_root_motion() {
    let mut engine = Engine::new();
    let root = engine.scene.create_game_object("Character");
    let arm = engine.scene.create_child(root, "Arm").unwrap();

    let mut base = AnimationClip::new("Run").with_looped(true);
    base.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(10.0, 0.0, 0.0)),
        ],
    ));
    base.add_track(AnimationTrack::position(
        "Arm",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(2.0, 0.0, 0.0)),
        ],
    ));
    let mut upper = AnimationClip::new("Upper").with_looped(true);
    upper.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(100.0, 0.0, 0.0)),
        ],
    ));
    upper.add_track(AnimationTrack::position(
        "Arm",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(20.0, 0.0, 0.0)),
        ],
    ));

    let mut animator = Animator::from_clips([base, upper]);
    animator.add_layer(
        AnimationLayer::new("UpperLayer", "Upper")
            .with_mask(["Arm"])
            .with_weight(0.0),
    );
    engine.scene.get_mut(root).unwrap().add(animator);
    let ecs = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs, root));

    let issued = Rc::new(Cell::new(false));
    let issued_flag = Rc::clone(&issued);
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "enable_layer", move |world| {
            if issued_flag.get() {
                return;
            }
            issued_flag.set(true);
            let commands = world
                .resource_mut::<AnimationCommands>()
                .expect("engine inserts AnimationCommands");
            commands.set_layer_weight(ecs, "UpperLayer", 0.5);
            commands.set_layer_speed(ecs, "UpperLayer", 1.0);
            commands.set_layer_enabled(ecs, "UpperLayer", true);
            commands.set_layer_weight(ecs, "MissingLayer", 1.0);
            commands.set_layer_speed(ecs, "MissingLayer", 2.0);
            commands.set_layer_enabled(ecs, "MissingLayer", true);
        });
    let rooted = Rc::new(Cell::new(false));
    let rooted_flag = Rc::clone(&rooted);
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "enable_root_motion", move |world| {
            if rooted_flag.get() {
                return;
            }
            rooted_flag.set(true);
            let commands = world
                .resource_mut::<AnimationCommands>()
                .expect("engine inserts AnimationCommands");
            commands.set_root_motion(ecs, true);
        });
    let disabled = Rc::new(Cell::new(false));
    let disabled_flag = Rc::clone(&disabled);
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "disable_layer_later", move |world| {
            if disabled_flag.get() {
                return;
            }
            let time = world
                .resource::<EcsTime>()
                .map(|time| time.time)
                .unwrap_or(0.0);
            if time >= 0.55 {
                disabled_flag.set(true);
                if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                    commands.set_layer_enabled(ecs, "UpperLayer", false);
                }
            }
        });

    // Frame 1: Update sets the layer weight and FixedUpdate enables root motion. The base root
    // track is stripped (delta x=2.5, total x=2.5); the masked layer drives only the Arm path.
    engine.update(0.25);
    {
        let animator = engine.scene.get(root).unwrap().get::<Animator>().unwrap();
        let layer = animator.layer("UpperLayer").unwrap();
        assert_eq!(layer.weight, 0.5);
        assert!(layer.enabled);
        assert!(animator.layer("MissingLayer").is_none());
        assert!(animator.is_root_motion_enabled());
        assert!((animator.current_clip_time() - 0.25).abs() < 1e-4);
        assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-4);
        assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-4);
        assert!(engine.scene.local_position(root).x.abs() < 1e-4);
        assert!(
            (engine.ecs.get::<Transform>(ecs).unwrap().local_position.x).abs() < 1e-4,
            "stripped root motion must not move the linked ECS transform"
        );
        // Base Arm x=0.5; layer Arm x=5; weight 0.5 -> 2.75. Layer root track is masked out.
        assert!((engine.scene.local_position(arm).x - 2.75).abs() < 1e-3);
    }

    // Frame 2: root motion accumulates to 5.0 and the blended Arm reaches 5.5.
    engine.update(0.25);
    {
        let animator = engine.scene.get(root).unwrap().get::<Animator>().unwrap();
        assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-4);
        assert!((animator.total_root_motion().position.x - 5.0).abs() < 1e-4);
        assert!((engine.scene.local_position(root).x).abs() < 1e-4);
        assert!((engine.scene.local_position(arm).x - 5.5).abs() < 1e-3);
    }

    // Frame 3: Update disables the layer before animation steps. Base Arm reaches 1.2 and the
    // disabled layer clock stays at 0.5 s while root motion continues to 6.0.
    engine.update(0.1);
    {
        let animator = engine.scene.get(root).unwrap().get::<Animator>().unwrap();
        let layer = animator.layer("UpperLayer").unwrap();
        assert!(!layer.enabled);
        assert!((animator.layer_time("UpperLayer").unwrap() - 0.5).abs() < 1e-4);
        assert!((animator.root_motion_delta().position.x - 1.0).abs() < 1e-4);
        assert!((animator.total_root_motion().position.x - 6.0).abs() < 1e-4);
        assert!((engine.scene.local_position(root).x).abs() < 1e-4);
        assert!((engine.scene.local_position(arm).x - 1.2).abs() < 1e-3);
    }

    // Frame 4: a LateUpdate command resets the extracted motion after the animation step.
    engine
        .ecs
        .add_named_system(STAGE_LATE_UPDATE, "reset_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.reset_root_motion(ecs);
            }
        });
    engine.update(0.01);
    {
        let animator = engine.scene.get(root).unwrap().get::<Animator>().unwrap();
        assert!(animator.is_root_motion_enabled());
        assert!(animator.total_root_motion().is_zero());
        assert!(animator.root_motion_delta().is_zero());
    }

    // Frame 5: Update disables root motion. The base root track now drives the pose again and
    // the extracted deltas stay cleared.
    engine
        .ecs
        .add_named_system(STAGE_UPDATE, "disable_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.set_root_motion(ecs, false);
            }
        });
    engine.update(0.1);
    {
        let animator = engine.scene.get(root).unwrap().get::<Animator>().unwrap();
        assert!(!animator.is_root_motion_enabled());
        assert!(animator.total_root_motion().is_zero());
        assert!(animator.root_motion_delta().is_zero());
        assert!((animator.current_clip_time() - 0.71).abs() < 1e-4);
        assert!((engine.scene.local_position(root).x - 7.1).abs() < 1e-3);
        assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 7.1).abs() < 1e-3);
    }
    assert!(issued.get());
    assert!(rooted.get());
    assert!(disabled.get());
}

fn root_move_clip(name: &str, distance: f32) -> AnimationClip {
    let mut clip = AnimationClip::new(name).with_looped(true);
    clip.add_track(AnimationTrack::position(
        "",
        vec![
            Vec3Key::linear(0.0, Vec3::ZERO),
            Vec3Key::linear(1.0, Vec3::new(distance, 0.0, 0.0)),
        ],
    ));
    clip
}

fn root_walk_clip() -> AnimationClip {
    let mut clip = root_move_clip("Walk", 16.0);
    clip.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::IDENTITY),
            QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 90.0, 0.0))),
        ],
    ));
    clip
}

struct FixedPoseSampler {
    target: Entity,
    samples: Rc<RefCell<Vec<(f32, f32)>>>,
}

impl Behaviour for FixedPoseSampler {
    fn fixed_update(&mut self, engine: &mut Engine, _entity: Entity) {
        let x = engine.scene.local_position(self.target).x;
        let yaw = engine.scene.rotation(self.target).angle(Quat::IDENTITY);
        self.samples.borrow_mut().push((x, yaw));
    }
}

fn spawn_root_walker(
    engine: &mut Engine,
    animator: Animator,
    position: Vec3,
) -> (Entity, EcsEntity) {
    let walker = engine.scene.create_game_object("Walker");
    engine.scene.set_position(walker, position);
    {
        let object = engine.scene.get_mut(walker).unwrap();
        object.add(CharacterController::new(0.5, 2.0));
        object.add(animator);
    }
    let ecs = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs, walker));
    (walker, ecs)
}

#[test]
fn ecs_apply_root_motion_moves_linked_character_over_fixed_steps() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.125;
    engine.time.max_fixed_steps = 8;

    // Left face of the gate is at x = 6.0; the 0.5-radius capsule must stop near x = 5.5.
    let gate = engine.scene.create_game_object("Gate");
    engine.scene.set_position(gate, Vec3::new(6.5, 1.0, 0.0));
    engine
        .scene
        .get_mut(gate)
        .unwrap()
        .add(Collider::box_collider(Vec3::new(1.0, 2.0, 2.0)));

    let mut animator = Animator::from_clip(root_walk_clip());
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });

    // Frame 1: the fixed step runs before the first animation step, so no motion is pending yet.
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!(engine.scene.local_position(walker).x.abs() < 1e-4);
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }

    // Frame 2: the fixed step applies frame 1's motion through character_move and syncs the
    // linked ECS transform. Root rotation is composed on the character.
    engine.update(0.125);
    {
        let position = engine.scene.local_position(walker);
        let ecs_position = engine.ecs.get::<Transform>(ecs).unwrap().local_position;
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((position.x - 2.0).abs() < 1e-2, "walker x={}", position.x);
        assert!(
            (ecs_position.x - 2.0).abs() < 1e-2,
            "ecs x={}",
            ecs_position.x
        );
        assert!(
            (engine.scene.rotation(walker).angle(Quat::IDENTITY) - 11.25).abs() < 0.2,
            "yaw={}",
            engine.scene.rotation(walker).angle(Quat::IDENTITY)
        );
        // The fixed step consumed frame 1's delta; the animation step extracted 2.0 again.
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }

    // Frame 3: another fixed step moves the character to x = 4.0 and yaw 22.5 degrees.
    engine.update(0.125);
    {
        let position = engine.scene.local_position(walker);
        let ecs_position = engine.ecs.get::<Transform>(ecs).unwrap().local_position;
        assert!((position.x - 4.0).abs() < 1e-2, "walker x={}", position.x);
        assert!(
            (ecs_position.x - 4.0).abs() < 1e-2,
            "ecs x={}",
            ecs_position.x
        );
        assert!((engine.scene.rotation(walker).angle(Quat::IDENTITY) - 22.5).abs() < 0.2);
    }

    // Frame 4: the capsule slides into the gate and stops before passing it.
    engine.update(0.125);
    let blocked_x = engine.scene.local_position(walker).x;
    assert!(
        blocked_x > 5.0 && blocked_x < 5.75,
        "gate must stop the walker near x=5.5, got {blocked_x}"
    );
    assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - blocked_x).abs() < 1e-2);

    // Frames 5 and 6: further root motion is still blocked by the gate. Rotation still applies.
    engine.update(0.125);
    engine.update(0.125);
    let final_x = engine.scene.local_position(walker).x;
    assert!(
        final_x > 5.0 && final_x < 5.75,
        "walker passed the gate: {final_x}"
    );
    assert!((final_x - blocked_x).abs() < 0.05);
    let yaw = engine.scene.rotation(walker).angle(Quat::IDENTITY);
    assert!((yaw - 56.25).abs() < 0.3, "yaw={yaw}");
    let ecs_transform = engine.ecs.get::<Transform>(ecs).unwrap().clone();
    assert!((ecs_transform.local_position.x - final_x).abs() < 1e-2);
    assert!((ecs_transform.local_rotation.angle(Quat::IDENTITY) - yaw).abs() < 0.2);
}

#[test]
fn ecs_reset_root_motion_clears_pending_linked_motion() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.125;
    engine.time.max_fixed_steps = 8;

    let mut animator = Animator::from_clip(root_walk_clip());
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });
    let reset_enabled = Rc::new(Cell::new(false));
    let reset_flag = Rc::clone(&reset_enabled);
    engine
        .ecs
        .add_named_system(STAGE_LATE_UPDATE, "reset_root_motion", move |world| {
            if reset_flag.get() {
                if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                    commands.reset_root_motion(ecs);
                }
            }
        });

    // Four updates run three fixed-step applications: the walker reaches x = 6.0 and frame 4's
    // animation step leaves one more 2.0 delta pending.
    for _ in 0..4 {
        engine.update(0.125);
    }
    assert!((engine.scene.local_position(walker).x - 6.0).abs() < 1e-2);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }

    // Frame 5 applies the pending delta, then LateUpdate resets the fresh delta from frame 5.
    reset_enabled.set(true);
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 8.0).abs() < 1e-2);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!(animator.is_root_motion_enabled());
        assert!(animator.root_motion_delta().is_zero());
        assert!(animator.total_root_motion().is_zero());
    }

    // Frames 6 and 7: reset after each animation step leaves nothing for the next fixed step.
    engine.update(0.125);
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 8.0).abs() < 1e-4);
    assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 8.0).abs() < 1e-4);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!(animator.is_root_motion_enabled());
        assert!(animator.root_motion_delta().is_zero());
        assert!(animator.total_root_motion().is_zero());
    }

    // Stop resetting: the next animation step extracts 2.0 and the following fixed step moves it.
    reset_enabled.set(false);
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 8.0).abs() < 1e-4);
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 10.0).abs() < 1e-2);
    assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 10.0).abs() < 1e-2);
}

#[test]
fn ecs_controller_state_root_motion_moves_linked_character() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.125;
    engine.time.max_fixed_steps = 8;

    let mut controller = AnimatorController::new("Locomotion");
    controller.add_parameter(AnimatorParameter::bool("run", false));
    controller.add_state(AnimatorState::new(
        "Walk",
        Some(root_move_clip("Walk", 16.0)),
    ));
    controller.add_state(AnimatorState::new("Run", Some(root_move_clip("Run", 32.0))));
    controller.add_transition(
        "Walk",
        AnimatorTransition::new("Run")
            .with_condition(AnimatorCondition::if_set("run"))
            .with_duration(0.5),
    );
    let mut animator = Animator::new(controller);
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });

    // Frame 1: Walk extracts 2.0 with no pending motion to apply yet.
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert_eq!(animator.current_state(), "Walk");
        assert!(engine.scene.local_position(walker).x.abs() < 1e-4);
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }
    // Frame 2: the fixed step applies frame 1's Walk motion and the state keeps walking.
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 2.0).abs() < 1e-2);

    // Frame 3: trigger Walk -> Run with a 0.5 s crossfade. The transition frame extracts Walk.
    engine
        .scene
        .get_mut(walker)
        .unwrap()
        .get_mut::<Animator>()
        .unwrap()
        .set_bool("run", true);
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert_eq!(animator.current_state(), "Run");
        assert!(animator.is_transitioning());
        assert!((engine.scene.local_position(walker).x - 4.0).abs() < 1e-2);
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }

    // Frame 4: the fixed step applies 2.0. The animation step blends Walk (2.0) and Run (4.0)
    // at crossfade alpha 0.25, extracting 2.5 and storing it for the next fixed step.
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 6.0).abs() < 1e-2);
        assert!((animator.root_motion_delta().position.x - 2.5).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 2.5).abs() < 1e-3);
    }

    // Frame 5: applies 2.5 to x = 8.5; the next crossfade step blends to 3.0 at alpha 0.5.
    engine.update(0.125);
    let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
    assert_eq!(animator.current_state(), "Run");
    assert!(animator.is_transitioning());
    assert!((engine.scene.local_position(walker).x - 8.5).abs() < 1e-2);
    let ecs_x = engine.ecs.get::<Transform>(ecs).unwrap().local_position.x;
    assert!((ecs_x - 8.5).abs() < 1e-2, "ecs x={ecs_x}");
    assert!((animator.root_motion_delta().position.x - 3.0).abs() < 1e-3);
    assert!((animator.total_root_motion().position.x - 3.0).abs() < 1e-3);
}

#[test]
fn ecs_apply_root_motion_requires_active_enabled_controller() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.125;
    engine.time.max_fixed_steps = 8;

    let mut animator = Animator::from_clip(root_move_clip("Walk", 16.0));
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));

    // Frame 1: extraction produces a pending 2.0 delta.
    engine.update(0.125);
    assert!(engine.scene.local_position(walker).x.abs() < 1e-4);

    // Disabled controller: apply_root_motion leaves the extracted delta untouched.
    engine
        .scene
        .get_mut(walker)
        .unwrap()
        .get_mut::<CharacterController>()
        .unwrap()
        .enabled = false;
    engine
        .ecs
        .resource_mut::<AnimationCommands>()
        .unwrap()
        .apply_root_motion(ecs);
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!(engine.scene.local_position(walker).x.abs() < 1e-4);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
    }

    // Re-enabled controller: one Update-stage call consumes the 0.125 s share of the 4.0
    // accumulated over two frames (half), leaving the rest for later stages.
    engine
        .scene
        .get_mut(walker)
        .unwrap()
        .get_mut::<CharacterController>()
        .unwrap()
        .enabled = true;
    engine
        .ecs
        .resource_mut::<AnimationCommands>()
        .unwrap()
        .apply_root_motion(ecs);
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 2.0).abs() < 1e-2);
        assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 2.0).abs() < 1e-2);
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
    }

    // Inactive object: apply_root_motion leaves the pending motion untouched and the animation
    // step does not advance it.
    engine.scene.set_active(walker, false);
    engine
        .ecs
        .resource_mut::<AnimationCommands>()
        .unwrap()
        .apply_root_motion(ecs);
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 2.0).abs() < 1e-4);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
        assert!(animator.root_motion_delta().is_zero());
    }

    // Active again: a 0.125 s slice of the preserved motion applies (x = 4.0) while animation
    // adds its next delta.
    engine.scene.set_active(walker, true);
    engine
        .ecs
        .resource_mut::<AnimationCommands>()
        .unwrap()
        .apply_root_motion(ecs);
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 4.0).abs() < 1e-2);
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
    }

    // Linked animator without a CharacterController: motion is extracted but never applied.
    let no_controller = engine.scene.create_game_object("NoController");
    engine
        .scene
        .set_position(no_controller, Vec3::new(0.0, 1.0, 2.0));
    let mut animator = Animator::from_clip(root_move_clip("Walk", 16.0));
    animator.set_root_motion(true);
    engine.scene.get_mut(no_controller).unwrap().add(animator);
    let ecs_b = engine.ecs.spawn();
    assert!(engine.link_ecs_entity(ecs_b, no_controller));
    engine.update(0.125);
    engine
        .ecs
        .resource_mut::<AnimationCommands>()
        .unwrap()
        .apply_root_motion(ecs_b);
    engine.update(0.125);
    {
        let animator = engine
            .scene
            .get(no_controller)
            .unwrap()
            .get::<Animator>()
            .unwrap();
        assert!(engine.scene.local_position(no_controller).x.abs() < 1e-4);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
    }
}

#[test]
fn ecs_apply_root_motion_in_late_update_uses_fresh_motion() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.125;
    engine.time.max_fixed_steps = 8;

    let mut animator = Animator::from_clip(root_move_clip("Walk", 16.0));
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_LATE_UPDATE, "apply_fresh_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });

    // LateUpdate runs after the animation step, so the same frame's extraction is consumed.
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 2.0).abs() < 1e-2);
        assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 2.0).abs() < 1e-2);
        assert!(animator.root_motion_delta().is_zero());
        assert!(animator.total_root_motion().is_zero());
    }
    engine.update(0.125);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 4.0).abs() < 1e-2);
        assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 4.0).abs() < 1e-2);
        assert!(animator.total_root_motion().is_zero());
    }
}

#[test]
fn ecs_apply_root_motion_splits_pending_motion_across_fixed_steps_in_one_frame() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.0625;
    engine.time.max_fixed_steps = 8;

    let mut animator = Animator::from_clip(root_walk_clip());
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });
    let samples = Rc::new(RefCell::new(Vec::new()));
    let observer = engine.scene.create_game_object("PoseSampler");
    assert!(engine.add_behaviour(
        observer,
        FixedPoseSampler {
            target: walker,
            samples: Rc::clone(&samples),
        }
    ));

    // Frame 1: one fixed step sees no pending motion; animation extracts 1.0 unit and 5.625 deg.
    engine.update(0.0625);
    assert_eq!(samples.borrow().len(), 1);
    assert!((samples.borrow()[0].0).abs() < 1e-4);

    // Frame 2: four fixed steps run in one frame. Only the first has last frame's pending motion;
    // the next three steps see no pending delta.
    engine.update(0.25);
    {
        let seen = samples.borrow();
        assert_eq!(seen.len(), 5);
        let xs = [0.0, 0.0, 1.0, 1.0, 1.0];
        for (i, expected) in xs.iter().enumerate() {
            assert!(
                (seen[i].0 - expected).abs() < 1e-2,
                "frame 2 fixed sample {i}: x={}, expected {expected}",
                seen[i].0
            );
        }
    }
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 1.0).abs() < 1e-2);
        assert!((animator.root_motion_delta().position.x - 4.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
        assert!((animator.total_root_motion().rotation.angle(Quat::IDENTITY) - 22.5).abs() < 0.2);
    }

    // Frame 3: four fixed steps share the 0.25 s pending frame; each step applies a quarter of the
    // pending translation and rotation (1.0 unit and 5.625 degrees).
    engine.update(0.25);
    {
        let seen = samples.borrow();
        assert_eq!(seen.len(), 9);
        let expected = [(1.0, 5.625), (2.0, 11.25), (3.0, 16.875), (4.0, 22.5)];
        for (i, (ex, ey)) in expected.iter().enumerate() {
            let (x, yaw) = seen[5 + i];
            assert!(
                (x - ex).abs() < 1e-2,
                "frame 3 fixed sample {i}: x={x}, expected {ex}"
            );
            assert!(
                (yaw - ey).abs() < 0.2,
                "frame 3 fixed sample {i}: yaw={yaw}, expected {ey}"
            );
        }
    }
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((engine.scene.local_position(walker).x - 5.0).abs() < 1e-2);
        let yaw = engine.scene.rotation(walker).angle(Quat::IDENTITY);
        assert!((yaw - 28.125).abs() < 0.3, "yaw={yaw}");
        assert!((animator.root_motion_delta().position.x - 4.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
        assert!((animator.root_motion_delta().rotation.angle(Quat::IDENTITY) - 22.5).abs() < 0.2);
        let ecs_x = engine.ecs.get::<Transform>(ecs).unwrap().local_position.x;
        assert!((ecs_x - 5.0).abs() < 1e-2, "ecs x={ecs_x}");
    }
    let cc = engine
        .scene
        .get(walker)
        .unwrap()
        .get::<CharacterController>()
        .unwrap();
    assert!(
        (cc.velocity.x - 16.0).abs() < 1e-2,
        "each fixed step reports its own velocity, got {}",
        cc.velocity.x
    );
}

#[test]
fn ecs_apply_root_motion_keeps_pending_motion_over_skipped_fixed_steps() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.25;
    engine.time.max_fixed_steps = 8;

    let mut animator = Animator::from_clip(root_move_clip("Walk", 16.0));
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });

    // Frame 1 is shorter than one fixed step: no fixed step runs and the 2.0 delta stays pending.
    engine.update(0.125);
    assert!(engine.scene.local_position(walker).x.abs() < 1e-4);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }

    // Frame 2 runs the first fixed step (0.25 s): it consumes the preserved 2.0 pending delta.
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 2.0).abs() < 1e-2);
    assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 2.0).abs() < 1e-2);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }

    // Frame 3 skips a fixed step while motion is already pending; the next animation step adds to it.
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 2.0).abs() < 1e-4);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.root_motion_delta().position.x - 2.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
    }

    // Frame 4's fixed step consumes the accumulated 4.0 in one step because its 0.25 s covers all
    // pending time, including the skipped frame.
    engine.update(0.125);
    assert!((engine.scene.local_position(walker).x - 6.0).abs() < 1e-2);
    assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 6.0).abs() < 1e-2);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }
}

#[test]
fn ecs_controller_state_root_motion_splits_and_carries_across_fixed_steps() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.125;
    engine.time.max_fixed_steps = 8;

    let mut controller = AnimatorController::new("Locomotion");
    controller.add_state(AnimatorState::new(
        "Walk",
        Some(root_move_clip("Walk", 16.0)),
    ));
    let mut animator = Animator::new(controller);
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });

    // Frame 1: the fixed step sees no pending motion; Walk extracts 2.0.
    engine.update(0.125);
    assert!(engine.scene.local_position(walker).x.abs() < 1e-4);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.total_root_motion().position.x - 2.0).abs() < 1e-3);
    }

    // Frame 2: two fixed steps run; only the first consumes the pending 2.0, then the 0.25 s
    // animation step queues 4.0.
    engine.update(0.25);
    assert!((engine.scene.local_position(walker).x - 2.0).abs() < 1e-2);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.root_motion_delta().position.x - 4.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
    }

    // Frame 3: two fixed steps split the 4.0 queued over 0.25 s, moving 2.0 each to x = 6.0.
    engine.update(0.25);
    assert!((engine.scene.local_position(walker).x - 6.0).abs() < 1e-2);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
    }

    // Frame 4 skips a fixed step; the 0.0625 s animation delta adds to the pending 4.0.
    engine.update(0.0625);
    assert!((engine.scene.local_position(walker).x - 6.0).abs() < 1e-4);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.root_motion_delta().position.x - 1.0).abs() < 1e-3);
        assert!((animator.total_root_motion().position.x - 5.0).abs() < 1e-3);
    }

    // Frame 5 runs one fixed step of 0.125 s against 0.3125 s of pending time: it applies 2.0 of
    // the 5.0 pending motion, leaving 3.0 queued before the next 1.0 animation delta.
    engine.update(0.0625);
    assert!((engine.scene.local_position(walker).x - 8.0).abs() < 1e-2);
    assert!((engine.ecs.get::<Transform>(ecs).unwrap().local_position.x - 8.0).abs() < 1e-2);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        assert!((animator.total_root_motion().position.x - 4.0).abs() < 1e-3);
    }
}

#[test]
fn ecs_apply_root_motion_applies_tiny_deltas() {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = 0.001;
    engine.time.max_fixed_steps = 8;

    let mut clip = root_move_clip("Tiny", 0.0004);
    clip.add_track(AnimationTrack::rotation(
        "",
        vec![
            QuatKey::linear(0.0, Quat::IDENTITY),
            QuatKey::linear(1.0, Quat::from_euler(Vec3::new(0.0, 0.1, 0.0))),
        ],
    ));
    let mut animator = Animator::from_clip(clip);
    animator.set_root_motion(true);
    let (walker, _ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(_ecs);
            }
        });

    // Frame 1 queues 4e-7 units and 0.0001 degrees, both below RootMotion::is_zero tolerances.
    engine.update(0.001);
    assert!(engine.scene.local_position(walker).x.abs() < 1e-9);
    {
        let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
        let delta = animator.root_motion_delta();
        assert!(delta.position.x > 0.0 && delta.position.x < 1e-6);
        assert!(delta.is_zero(), "the tolerance helper treats this as zero");
    }

    // Frame 2 applies that tiny slice through character_move instead of dropping it.
    engine.update(0.001);
    let x = engine.scene.local_position(walker).x;
    assert!(x > 1e-8 && x < 1e-5, "walker x={x}");
    let rotation = engine.scene.rotation(walker);
    assert!(
        rotation.x.abs() + rotation.y.abs() + rotation.z.abs() > 1e-8,
        "tiny root rotation was dropped"
    );
}

struct FrameRateTotals {
    applied_x: f32,
    pending_x: f32,
    applied_yaw: f32,
    pending_yaw: f32,
    drained_x: f32,
    drained_yaw: f32,
}

fn run_root_motion_at_frame_rate(frame_dt: f32, fixed_dt: f32, duration: f32) -> FrameRateTotals {
    let mut engine = Engine::new();
    engine.time.fixed_delta_time = fixed_dt;
    engine.time.max_fixed_steps = 8;
    let mut animator = Animator::from_clip(root_walk_clip());
    animator.set_root_motion(true);
    let (walker, ecs) = spawn_root_walker(&mut engine, animator, Vec3::new(0.0, 1.0, 0.0));
    engine
        .ecs
        .add_named_system(STAGE_FIXED_UPDATE, "apply_root_motion", move |world| {
            if let Some(commands) = world.resource_mut::<AnimationCommands>() {
                commands.apply_root_motion(ecs);
            }
        });
    let frames = (duration / frame_dt).round() as usize;
    for _ in 0..frames {
        engine.update(frame_dt);
    }
    let applied_x = engine.scene.local_position(walker).x;
    let applied_yaw = engine.scene.rotation(walker).angle(Quat::IDENTITY);
    let pending = engine
        .scene
        .get(walker)
        .unwrap()
        .get::<Animator>()
        .unwrap()
        .total_root_motion();
    let pending_x = pending.position.x;
    let pending_yaw = pending.rotation.angle(Quat::IDENTITY);

    // Stop extraction and advance one frame with enough fixed steps to drain pending motion.
    engine
        .scene
        .get_mut(walker)
        .unwrap()
        .get_mut::<Animator>()
        .unwrap()
        .set_speed(0.0);
    engine.update(0.25);
    let drained_x = engine.scene.local_position(walker).x;
    let drained_yaw = engine.scene.rotation(walker).angle(Quat::IDENTITY);
    let animator = engine.scene.get(walker).unwrap().get::<Animator>().unwrap();
    assert!(animator.total_root_motion().is_zero());
    let ecs_x = engine.ecs.get::<Transform>(ecs).unwrap().local_position.x;
    assert!(
        (ecs_x - drained_x).abs() < 1e-2,
        "ecs x={ecs_x}, scene x={drained_x}"
    );
    FrameRateTotals {
        applied_x,
        pending_x,
        applied_yaw,
        pending_yaw,
        drained_x,
        drained_yaw,
    }
}

#[test]
fn ecs_root_motion_total_matches_across_frame_rates() {
    let fixed_dt = 0.125;
    let slow = run_root_motion_at_frame_rate(0.25, fixed_dt, 1.0);
    let fast = run_root_motion_at_frame_rate(0.0625, fixed_dt, 1.0);

    // At equal simulation time, applied plus pending translation and rotation match across frame
    // rates even though each run holds its last animation frame as pending motion.
    assert!(slow.pending_x > 0.0 && fast.pending_x > 0.0);
    let slow_total_x = slow.applied_x + slow.pending_x;
    let fast_total_x = fast.applied_x + fast.pending_x;
    assert!((slow_total_x - 16.0).abs() < 1e-2, "slow x={slow_total_x}");
    assert!((fast_total_x - 16.0).abs() < 1e-2, "fast x={fast_total_x}");
    assert!((slow_total_x - fast_total_x).abs() < 1e-3);

    let slow_total_yaw = slow.applied_yaw + slow.pending_yaw;
    let fast_total_yaw = fast.applied_yaw + fast.pending_yaw;
    assert!(
        (slow_total_yaw - 90.0).abs() < 0.5,
        "slow yaw={slow_total_yaw}"
    );
    assert!(
        (fast_total_yaw - 90.0).abs() < 0.5,
        "fast yaw={fast_total_yaw}"
    );
    assert!((slow_total_yaw - fast_total_yaw).abs() < 0.2);

    // Draining pending motion gives the same final translation and rotation.
    assert!(
        (slow.drained_x - 16.0).abs() < 1e-2,
        "slow drained x={}",
        slow.drained_x
    );
    assert!(
        (fast.drained_x - 16.0).abs() < 1e-2,
        "fast drained x={}",
        fast.drained_x
    );
    assert!((slow.drained_x - fast.drained_x).abs() < 1e-3);
    assert!(
        (slow.drained_yaw - 90.0).abs() < 0.5,
        "slow drained yaw={}",
        slow.drained_yaw
    );
    assert!(
        (fast.drained_yaw - 90.0).abs() < 0.5,
        "fast drained yaw={}",
        fast.drained_yaw
    );
    assert!((slow.drained_yaw - fast.drained_yaw).abs() < 0.2);
}

fn add_layered_cube(
    engine: &mut Engine,
    name: &str,
    color: Color,
    layer: i32,
    position: Vec3,
    scale: f32,
) -> Entity {
    let entity = engine.scene.create_game_object(name);
    engine.scene.set_position(entity, position);
    engine.scene.set_scale(entity, Vec3::splat(scale));
    let object = engine.scene.get_mut(entity).unwrap();
    object.layer = layer;
    object.add(MeshFilter {
        mesh: Some(Mesh::cube()),
    });
    object.add(MeshRenderer::new(Material::unlit(color)));
    entity
}

fn configure_clear_camera(
    engine: &mut Engine,
    entity: Entity,
    flags: CameraClearFlags,
    color: Color,
    depth: i32,
) {
    engine.scene.set_position(entity, Vec3::new(0.0, 0.0, -5.0));
    let camera = engine
        .scene
        .get_mut(entity)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap();
    camera.set_clear_flags(flags);
    camera.clear_color = color;
    camera.depth = depth;
}

#[test]
fn engine_clear_flags_preserve_color_and_depth_between_cameras() {
    let mut engine = Engine::new();
    let cam_a = engine.create_camera();
    let cam_b = engine.scene.create_game_object("Second Camera");
    engine.scene.get_mut(cam_b).unwrap().add(Camera::default());
    let is_red = |c: Color| c.r > 0.65 && c.g < 0.25 && c.b < 0.25;
    let is_green = |c: Color| c.g > 0.65 && c.r < 0.25 && c.b < 0.25;
    let is_blue = |c: Color| c.b > 0.65 && c.r < 0.25 && c.g < 0.25;

    // Near red cube on layer 1 for camera A; farther blue cube on layer 2 for camera B.
    add_layered_cube(&mut engine, "Near", Color::RED, 1, Vec3::ZERO, 2.0);
    let far = add_layered_cube(
        &mut engine,
        "Far",
        Color::BLUE,
        2,
        Vec3::new(0.0, 0.0, 2.0),
        1.0,
    );
    configure_clear_camera(
        &mut engine,
        cam_a,
        CameraClearFlags::SolidColor,
        Color::GREEN,
        0,
    );
    configure_clear_camera(
        &mut engine,
        cam_b,
        CameraClearFlags::DepthOnly,
        Color::BLACK,
        1,
    );
    engine
        .scene
        .get_mut(cam_a)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .culling_mask = 1 << 1;
    engine
        .scene
        .get_mut(cam_b)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .culling_mask = 1 << 2;

    // DepthOnly clears camera B's depth, so its farther blue cube draws over camera A's red cube,
    // while camera A's color remains outside the blue cube and on camera B's uncovered pixels.
    let image = engine.render(120, 80).unwrap();
    let center = image.pixel(60, 40);
    assert!(
        is_blue(center),
        "DepthOnly must clear earlier depth and keep earlier color: {center:?}"
    );
    let ring = image.pixel(72, 40);
    assert!(
        is_red(ring),
        "DepthOnly must preserve lower camera color where no new geometry draws: {ring:?}"
    );
    let corner = image.pixel(2, 2);
    assert!(
        is_green(corner),
        "DepthOnly must preserve lower camera background: {corner:?}"
    );

    // Nothing keeps both color and depth, so the farther blue cube is hidden by the red cube.
    configure_clear_camera(
        &mut engine,
        cam_b,
        CameraClearFlags::Nothing,
        Color::BLACK,
        1,
    );
    let image = engine.render(120, 80).unwrap();
    let center = image.pixel(60, 40);
    assert!(
        is_red(center),
        "Nothing must keep earlier depth so farther geometry is occluded: {center:?}"
    );
    assert!(is_green(image.pixel(2, 2)));

    // Moving the blue cube in front of the red cube lets Nothing draw it over the red one.
    engine.scene.set_position(far, Vec3::new(0.0, 0.0, -2.0));
    let image = engine.render(120, 80).unwrap();
    let center = image.pixel(60, 40);
    assert!(
        is_blue(center),
        "Nothing must draw closer geometry over earlier cameras: {center:?}"
    );

    // With no drawable geometry, both flags keep camera A's color in the camera B viewport.
    engine.scene.set_position(far, Vec3::new(0.0, 0.0, 2.0));
    engine
        .scene
        .get_mut(cam_b)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .culling_mask = 0;
    for flags in [CameraClearFlags::DepthOnly, CameraClearFlags::Nothing] {
        configure_clear_camera(&mut engine, cam_b, flags, Color::BLACK, 1);
        let image = engine.render(120, 80).unwrap();
        assert!(
            is_red(image.pixel(60, 40)) && is_green(image.pixel(2, 2)),
            "{flags:?} with no geometry must not clear color"
        );
    }
}

#[test]
fn engine_render_to_texture_targets_keep_main_image_and_target_resolution() {
    let mut engine = Engine::new();
    let cam_main = engine.create_camera();
    let cam_mini = engine.scene.create_game_object("Minimap Camera");
    engine
        .scene
        .get_mut(cam_mini)
        .unwrap()
        .add(Camera::default());
    let is_red = |c: Color| c.r > 0.65 && c.g < 0.25 && c.b < 0.25;
    let is_green = |c: Color| c.g > 0.65 && c.r < 0.25 && c.b < 0.25;
    let is_blue = |c: Color| c.b > 0.65 && c.r < 0.25 && c.g < 0.25;

    add_layered_cube(&mut engine, "Cube", Color::RED, 0, Vec3::ZERO, 1.0);
    configure_clear_camera(
        &mut engine,
        cam_main,
        CameraClearFlags::SolidColor,
        Color::GREEN,
        0,
    );
    {
        let camera = engine
            .scene
            .get_mut(cam_main)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.culling_mask = 0;
    }
    configure_clear_camera(
        &mut engine,
        cam_mini,
        CameraClearFlags::SolidColor,
        Color::BLUE,
        5,
    );
    {
        let camera = engine
            .scene
            .get_mut(cam_mini)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.target_texture = Some("Minimap".to_string());
    }
    engine.create_render_texture("Minimap", 32, 24);

    let main = engine.render(120, 80).unwrap();
    assert!(
        is_green(main.pixel(60, 40)),
        "render-target camera must not composite into the main image: {:?}",
        main.pixel(60, 40)
    );
    let mini = engine.render_texture("Minimap").unwrap();
    assert_eq!((mini.width(), mini.height()), (32, 24));
    assert!(
        is_red(mini.pixel(16, 12)),
        "render target must draw the scene at target resolution: {:?}",
        mini.pixel(16, 12)
    );
    assert!(
        is_blue(mini.pixel(16, 1)),
        "render target clear color must fill uncovered pixels: {:?}",
        mini.pixel(16, 1)
    );
    let texture = mini.to_texture();
    assert_eq!(texture.name, "Minimap");
    assert_eq!((texture.width, texture.height), (32, 24));

    // DepthOnly without drawable geometry preserves the previous target image.
    {
        let camera = engine
            .scene
            .get_mut(cam_mini)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.set_clear_flags(CameraClearFlags::DepthOnly);
        camera.culling_mask = 0;
    }
    let _ = engine.render(120, 80).unwrap();
    let mini = engine.render_texture("Minimap").unwrap();
    assert!(
        is_red(mini.pixel(16, 12)) && is_blue(mini.pixel(16, 1)),
        "DepthOnly target must keep prior target color"
    );

    // Unknown target names are created lazily at the main render size.
    {
        let camera = engine
            .scene
            .get_mut(cam_mini)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.set_clear_flags(CameraClearFlags::SolidColor);
        camera.clear_color = Color::BLUE;
        camera.target_texture = Some("Lazy".to_string());
    }
    let main = engine.render(120, 80).unwrap();
    assert!(is_green(main.pixel(60, 40)));
    let lazy = engine.render_texture("Lazy").unwrap();
    assert_eq!((lazy.width(), lazy.height()), (120, 80));
    assert!(
        is_blue(lazy.pixel(60, 40)),
        "lazy target must render at the main render size: {:?}",
        lazy.pixel(60, 40)
    );
    assert_eq!(engine.render_textures.len(), 2);
    assert!(engine.render_texture("Missing").is_none());
    assert!(engine.render_texture_mut("Lazy").is_some());
}

#[test]
fn engine_translucent_camera_ui_blends_over_preserved_camera_color() {
    let mut engine = Engine::new();
    let cam_a = engine.create_camera();
    let cam_b = engine.scene.create_game_object("Half UI Camera");
    engine.scene.get_mut(cam_b).unwrap().add(Camera::default());
    configure_clear_camera(
        &mut engine,
        cam_a,
        CameraClearFlags::SolidColor,
        Color::GREEN,
        0,
    );
    configure_clear_camera(
        &mut engine,
        cam_b,
        CameraClearFlags::DepthOnly,
        Color::BLACK,
        1,
    );
    {
        let camera_a = engine
            .scene
            .get_mut(cam_a)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera_a.far_clip_plane = 5.0;
    }
    {
        let camera_b = engine
            .scene
            .get_mut(cam_b)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera_b.far_clip_plane = 12.0;
    }
    let canvas = engine.scene.create_game_object("Half Canvas");
    engine.scene.get_mut(canvas).unwrap().add(
        Canvas::with_render_mode(CanvasRenderMode::ScreenSpaceCamera).with_plane_distance(10.0),
    );
    let fill = engine.scene.create_child(canvas, "Half Red").unwrap();
    {
        let obj = engine.scene.get_mut(fill).unwrap();
        obj.add(RectTransform::center(Vec2::new(60.0, 40.0)));
        obj.add(Image::colored(Color::new(1.0, 0.0, 0.0, 0.5)));
    }

    let image = engine.render(120, 80).unwrap();
    let center = image.pixel(60, 40);
    assert!(
        (center.r - 0.5).abs() < 0.12 && center.g > 0.3 && center.g < 0.7 && center.b < 0.1,
        "half-alpha UI over preserved green must not double-multiply red: {center:?}"
    );
    let corner = image.pixel(2, 2);
    assert!(
        corner.g > 0.65 && corner.r < 0.25 && corner.b < 0.25,
        "outside the UI canvas the lower camera background stays: {corner:?}"
    );
}

#[test]
fn engine_shared_render_target_composites_cameras_and_skips_overlay_ui() {
    let mut engine = Engine::new();
    let cam_main = engine.create_camera();
    let cam_a = engine.scene.create_game_object("Target A");
    engine.scene.get_mut(cam_a).unwrap().add(Camera::default());
    let cam_b = engine.scene.create_game_object("Target B");
    engine.scene.get_mut(cam_b).unwrap().add(Camera::default());
    let is_red = |c: Color| c.r > 0.65 && c.g < 0.25 && c.b < 0.25;
    let is_green = |c: Color| c.g > 0.65 && c.r < 0.25 && c.b < 0.25;
    let is_blue = |c: Color| c.b > 0.65 && c.r < 0.25 && c.g < 0.25;

    add_layered_cube(&mut engine, "Blue", Color::BLUE, 2, Vec3::ZERO, 1.0);
    configure_clear_camera(
        &mut engine,
        cam_main,
        CameraClearFlags::SolidColor,
        Color::from_rgb8(20, 20, 20),
        0,
    );
    configure_clear_camera(
        &mut engine,
        cam_a,
        CameraClearFlags::SolidColor,
        Color::RED,
        1,
    );
    configure_clear_camera(
        &mut engine,
        cam_b,
        CameraClearFlags::DepthOnly,
        Color::BLACK,
        2,
    );
    {
        let camera = engine
            .scene
            .get_mut(cam_main)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.culling_mask = 0;
    }
    {
        let camera = engine
            .scene
            .get_mut(cam_a)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.culling_mask = 0;
        camera.target_texture = Some("Shared".to_string());
    }
    {
        let camera = engine
            .scene
            .get_mut(cam_b)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.culling_mask = 1 << 2;
        camera.target_texture = Some("Shared".to_string());
    }
    engine.create_render_texture("Shared", 32, 24);
    engine.ui_screen_size = Vec2::new(120.0, 80.0);
    let overlay = engine.scene.create_game_object("Overlay");
    engine.scene.get_mut(overlay).unwrap().add(Canvas::new());
    let fill = engine.scene.create_child(overlay, "Fill").unwrap();
    {
        let obj = engine.scene.get_mut(fill).unwrap();
        obj.add(RectTransform::center(Vec2::new(240.0, 160.0)));
        obj.add(Image::colored(Color::GREEN));
    }

    let main = engine.render(120, 80).unwrap();
    assert!(
        is_green(main.pixel(60, 40)),
        "overlay canvas must draw on the main image: {:?}",
        main.pixel(60, 40)
    );
    let shared = engine.render_texture("Shared").unwrap();
    assert_eq!((shared.width(), shared.height()), (32, 24));
    assert!(
        is_blue(shared.pixel(16, 12)),
        "higher-depth camera draws its blue cube over red in the shared target: {:?}",
        shared.pixel(16, 12)
    );
    let corner = shared.pixel(16, 1);
    assert!(
        is_red(corner),
        "lower-depth target camera red survives and overlay UI stays off the target: {corner:?}"
    );
    assert!(!is_green(corner));
}

#[test]
fn engine_render_target_repairs_malformed_buffers_without_panicking() {
    let mut engine = Engine::new();
    let camera = engine.create_camera();
    configure_clear_camera(
        &mut engine,
        camera,
        CameraClearFlags::SolidColor,
        Color::BLUE,
        0,
    );
    engine
        .scene
        .get_mut(camera)
        .unwrap()
        .get_mut::<Camera>()
        .unwrap()
        .target_texture = Some("Broken".to_string());
    engine.create_render_texture("Broken", 8, 8);
    {
        let target = engine.render_texture_mut("Broken").unwrap();
        target.image.width = 6;
        target.image.pixels.truncate(3);
        target.depth.truncate(1);
    }
    let _ = engine.render(40, 30).unwrap();
    let target = engine.render_texture("Broken").unwrap();
    assert_eq!((target.width(), target.height()), (6, 8));
    assert_eq!(target.image.pixels.len(), 48);
    assert_eq!(target.depth.len(), 48);
    let center = target.pixel(3, 4);
    assert!(
        center.b > 0.65 && center.r < 0.25 && center.g < 0.25,
        "normalized target must render its clear color: {center:?}"
    );
    {
        let target = engine.render_texture_mut("Broken").unwrap();
        target.image.width = 0;
        target.image.height = 0;
        target.image.pixels.clear();
        target.depth.clear();
    }
    let _ = engine.render(40, 30).unwrap();
    let target = engine.render_texture("Broken").unwrap();
    assert_eq!((target.width(), target.height()), (1, 1));
    assert_eq!(target.depth.len(), 1);
    let pixel = target.pixel(0, 0);
    assert!(pixel.b > 0.65 && pixel.r < 0.25 && pixel.g < 0.25);
}

#[test]
fn preferred_nothing_camera_keeps_shared_depth_for_ui_picking() {
    let mut engine = Engine::new();
    let cam_a = engine.create_camera();
    let cam_b = engine.scene.create_game_object("Nothing Camera");
    engine.scene.get_mut(cam_b).unwrap().add(Camera::default());
    configure_clear_camera(
        &mut engine,
        cam_a,
        CameraClearFlags::SolidColor,
        Color::GREEN,
        0,
    );
    configure_clear_camera(
        &mut engine,
        cam_b,
        CameraClearFlags::Nothing,
        Color::BLACK,
        1,
    );
    let blocker = engine.create_primitive(Primitive::Cube, "Blocker");
    engine.scene.set_scale(blocker, Vec3::splat(0.6));
    engine.scene.get_mut(blocker).unwrap().layer = 1;
    {
        let camera = engine
            .scene
            .get_mut(cam_a)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.culling_mask = 1 << 1;
    }
    {
        let camera = engine
            .scene
            .get_mut(cam_b)
            .unwrap()
            .get_mut::<Camera>()
            .unwrap();
        camera.culling_mask = 0;
    }
    engine.primary_camera = Some(cam_b);
    engine.ui_screen_size = Vec2::new(400.0, 300.0);
    let (_button, clicks) = add_world_click_button(&mut engine, Color::RED, 0);
    let canvas = engine.scene.parent(_button).unwrap();
    engine.scene.set_position(canvas, Vec3::new(0.0, 0.0, 1.0));

    // Camera A's cube remains visible through camera B's Nothing clear; world UI behind the
    // cube must stay hidden and must not take clicks under the preferred Nothing camera.
    let image = engine.render(400, 300).unwrap();
    let center = image.pixel(200, 150);
    assert!(
        !(center.r > 0.6 && center.g < 0.3 && center.b < 0.3),
        "hidden world UI must not draw over an earlier camera's cube: {center:?}"
    );
    click_engine_at(&mut engine, Vec2::new(200.0, 150.0));
    assert_eq!(
        clicks.get(),
        0,
        "preferred Nothing camera must keep visible shared depth for picking"
    );
    engine.render(400, 300).unwrap();
    click_engine_at(&mut engine, Vec2::new(226.0, 150.0));
    assert_eq!(
        clicks.get(),
        1,
        "world UI outside the blocker stays clickable under Nothing"
    );
}
