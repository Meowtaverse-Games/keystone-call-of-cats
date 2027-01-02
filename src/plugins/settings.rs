use bevy::{
    audio::{AudioSink, Volume},
    prelude::*,
    window::{
        Monitor, MonitorSelection, OnMonitor, PrimaryMonitor, PrimaryWindow, WindowMode,
        WindowPosition,
    },
};

use crate::{
    resources::{file_storage::FileStorageResource, settings::GameSettings},
    scenes::audio::BackgroundMusic,
};

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameSettings>()
            .add_systems(PostStartup, load_settings)
            .add_systems(
                Update,
                (
                    persist_settings,
                    apply_window_settings,
                    update_bgm_sink_volume.after(persist_settings),
                ),
            );
    }
}

fn load_settings(mut commands: Commands, storage: Option<Res<FileStorageResource>>) {
    let Some(storage) = storage else {
        return;
    };
    let loaded = GameSettings::load_or_default(storage.backend().as_ref());
    commands.insert_resource(loaded);
}

fn persist_settings(settings: Res<GameSettings>, storage: Option<Res<FileStorageResource>>) {
    if !settings.is_changed() {
        return;
    }

    let Some(storage) = storage else {
        return;
    };

    if let Err(err) = settings.persist(storage.backend().as_ref()) {
        warn!("Failed to save settings: {err}");
    }
}

#[derive(Default)]
enum WindowState {
    #[default]
    Startup,
    AwaitMonitor,
    Windowed,
    Fullscreen {
        size: Vec2,
        position: WindowPosition,
        monitor: Option<Entity>,
    },
}

/// Return the physical client size and outer top-left corner. Bevy reports
/// the whole monitor, so reserve logical space for borders, title and taskbar.
fn fit_window(
    monitor: &Monitor,
    logical_size: Vec2,
    position: WindowPosition,
) -> Option<(UVec2, IVec2)> {
    let scale = monitor.scale_factor as f32;
    let screen = monitor.physical_size();
    let margin = (Vec2::new(32., 96.) * scale).ceil().as_uvec2();
    if !scale.is_finite() || scale <= 0. || screen.cmple(margin).any() {
        return None;
    }
    let requested = (logical_size * scale).round().as_uvec2();
    let size = requested.min(screen - margin);
    let spare = (screen - margin - size).as_ivec2();
    // The title bar is below the outer top edge, so leave most of the
    // vertical margin below the client area.
    let origin = monitor.physical_position;
    let inset = IVec2::new((8. * scale).round() as i32, 0);
    let top_left = match position {
        WindowPosition::At(pos) if size == requested => pos.clamp(origin, origin + spare + inset),
        _ => origin + spare / 2 + inset,
    };
    Some((size, top_left))
}

fn apply_window_settings(
    settings: Res<GameSettings>,
    mut windows: Query<(&mut Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    monitors: Query<(&Monitor, Has<PrimaryMonitor>)>,
    mut state: Local<WindowState>,
) {
    if matches!(*state, WindowState::Windowed) && !settings.fullscreen
        || matches!(*state, WindowState::Fullscreen { .. }) && settings.fullscreen
    {
        return;
    }

    let Ok((mut window, on_monitor)) = windows.single_mut() else {
        return;
    };
    let current = on_monitor.map(|link| link.0);
    if settings.fullscreen {
        *state = WindowState::Fullscreen {
            size: window.size(),
            position: window.position,
            monitor: current,
        };
        window.mode = WindowMode::BorderlessFullscreen(MonitorSelection::Primary);
        return;
    }

    // Winit attaches OnMonitor after creation. Allow one hidden frame for it
    // before falling back to the primary monitor.
    if matches!(*state, WindowState::Startup) && current.is_none() && !window.visible {
        *state = WindowState::AwaitMonitor;
        return;
    }
    let (size, position, monitor) = match *state {
        WindowState::Fullscreen {
            size,
            position,
            monitor,
        } => {
            window.mode = WindowMode::Windowed;
            (size, position, monitor)
        }
        _ => (window.size(), window.position, current),
    };
    *state = WindowState::Windowed;
    let Some((monitor, _)) = monitor
        .and_then(|id| monitors.get(id).ok())
        .or_else(|| current.and_then(|id| monitors.get(id).ok()))
        .or_else(|| monitors.iter().find(|(_, primary)| *primary))
    else {
        return;
    };
    if let Some((size, position)) = fit_window(monitor, size, position) {
        window.resolution.set_physical_resolution(size.x, size.y);
        window.position = WindowPosition::At(position);
    }
}

fn update_bgm_sink_volume(
    settings: Res<GameSettings>,
    mut sinks: Query<&mut AudioSink, With<BackgroundMusic>>,
) {
    if !settings.is_changed() {
        return;
    }

    let target = settings.music_volume_linear();
    for mut sink in &mut sinks {
        // AudioSink reflects changes immediately during playback.
        sink.set_volume(Volume::Linear(target));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(width: u32, height: u32, scale: f64) -> Monitor {
        Monitor {
            name: None,
            physical_width: width,
            physical_height: height,
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: None,
            scale_factor: scale,
            video_modes: vec![],
        }
    }

    #[test]
    fn window_fits_independently_on_each_axis_with_room_for_decorations() {
        for (width, height, scale, expected) in [
            (1920, 1200, 1.75, UVec2::new(1864, 1032)),
            (1920, 1080, 1.75, UVec2::new(1864, 912)),
            (1920, 1080, 1.5, UVec2::new(1872, 936)),
            (1920, 1080, 1., UVec2::new(1280, 720)),
            (2560, 1440, 1., UVec2::new(1280, 720)),
            (2560, 1080, 1.5, UVec2::new(1920, 936)),
        ] {
            let mut display = monitor(width, height, scale);
            for origin in [IVec2::ZERO, IVec2::new(-1920, 200)] {
                display.physical_position = origin;
                let (size, pos) = fit_window(
                    &display,
                    Vec2::new(1280., 720.),
                    WindowPosition::At(origin + IVec2::splat(900)),
                )
                .unwrap();
                assert_eq!(size, expected);
                assert!(pos.cmpge(origin).all());
                let end = (pos - origin).as_uvec2() + size;
                assert!(end.x + (16. * scale) as u32 <= width);
                assert!(end.y + (96. * scale) as u32 <= height);
            }
        }
    }

    #[test]
    fn hidden_window_falls_back_to_primary_when_monitor_link_is_missing() {
        let mut app = App::new();
        app.init_resource::<GameSettings>()
            .add_systems(Update, apply_window_settings);
        let id = app
            .world_mut()
            .spawn((
                Window {
                    visible: false,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Window>(id).unwrap().position,
            WindowPosition::Automatic
        );
        app.world_mut()
            .spawn((monitor(1920, 1080, 1.75), PrimaryMonitor));
        app.update();
        assert_eq!(
            app.world().get::<Window>(id).unwrap().physical_size(),
            UVec2::new(1864, 912)
        );
    }

    #[test]
    fn fit_on_start_and_fullscreen_exit_preserves_user_resizes() {
        for fullscreen in [false, true] {
            let mut app = App::new();
            app.init_resource::<GameSettings>()
                .add_systems(Update, apply_window_settings);
            let world = app.world_mut();
            world.resource_mut::<GameSettings>().fullscreen = fullscreen;
            world.spawn((monitor(2560, 1440, 1.), PrimaryMonitor));
            let display = world.spawn(monitor(1920, 1200, 1.75)).id();
            let mut window = Window {
                visible: false,
                ..default()
            };
            window
                .resolution
                .set_scale_factor_and_apply_to_physical_size(1.75);
            let id = world
                .spawn((window, PrimaryWindow, OnMonitor(display)))
                .id();
            app.update();
            if fullscreen {
                app.world_mut()
                    .get_mut::<Window>(id)
                    .unwrap()
                    .resolution
                    .set_physical_resolution(2560, 1440);
                app.world_mut().resource_mut::<GameSettings>().fullscreen = false;
                app.update();
            }
            let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
            assert_eq!(window.mode, WindowMode::Windowed);
            assert_eq!(window.physical_size(), UVec2::new(1864, 1032));
            assert_eq!(window.position, WindowPosition::At(IVec2::new(14, 0)));
            assert!(!window.visible);
            window.resolution.set_physical_resolution(1700, 970);
            window.position = WindowPosition::At(IVec2::new(42, 24));
            app.update();
            app.world_mut().resource_mut::<GameSettings>().fullscreen = true;
            app.update();
            let mut window = app.world_mut().get_mut::<Window>(id).unwrap();
            assert_ne!(window.mode, WindowMode::Windowed);
            window.resolution.set_physical_resolution(1920, 1200);
            window.position = WindowPosition::At(IVec2::ZERO);
            app.world_mut().resource_mut::<GameSettings>().fullscreen = false;
            app.update();
            let window = app.world().get::<Window>(id).unwrap();
            assert_eq!(window.physical_size(), UVec2::new(1700, 970));
            assert_eq!(window.position, WindowPosition::At(IVec2::new(42, 24)));
        }
    }
}
