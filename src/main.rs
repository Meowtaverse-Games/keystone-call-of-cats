// Hide console window on Windows release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::{env, fs, sync::Arc};

use bevy::asset::AssetPlugin;
use bevy::{camera::ScalingMode, prelude::*, render::view::ColorGrading};

use bevy_fluent::prelude::*;

use bevy_egui::EguiPlugin;

use avian2d::debug_render::PhysicsDebugPlugin;

use keystone_blocks::VisualProgrammingPlugin;
use unic_langid::langid;

#[cfg(target_os = "windows")]
use bevy_embedded_assets::EmbeddedAssetPlugin;

mod config;
mod headless;
mod plugins;
mod resources;
mod scenes;
mod systems;
mod util;

use crate::resources::stage_catalog::StageId;
use crate::scenes::stage::systems::{
    flash_selected_stone_system, resize_editor_buffers_system, setup,
};
use crate::{
    config::*,
    plugins::*,
    resources::{
        chunk_grammar_map,
        game_state::GameState,
        launch_profile::{LaunchProfile, LaunchType},
        settings::GameSettings,
    },
    scenes::ScenesPlugin,
};

#[derive(Component)]
#[require(Camera2d)]
pub struct MainCamera;

fn main() {
    #[allow(unused_variables)]
    let steam_app_id = steam_app_id();

    let launch_profile = LaunchProfile::from_args(env::args().collect::<Vec<_>>().as_slice());
    if launch_profile.changed {
        println!("Launch profile: {:?}", launch_profile);
    }
    match launch_profile.launch_type {
        LaunchType::Replay => {
            if let Err(error) = headless::replay::run(&launch_profile) {
                eprintln!("Scenario replay failed: {error}");
                std::process::exit(2);
            }
            return;
        }
        LaunchType::HeadlessVerify
        | LaunchType::HeadlessAgent
        | LaunchType::HeadlessMeasureReach
        | LaunchType::HeadlessMeasureSnapshot => {
            if let Err(error) = headless::run(&launch_profile) {
                eprintln!("Headless verification failed: {error}");
                std::process::exit(2);
            }
            return;
        }
        LaunchType::ShowChunkGrammarAsciiMap => {
            chunk_grammar_map::show_ascii_map(
                launch_profile
                    .stage_id
                    .clone()
                    .unwrap_or_else(|| StageId::from("move-01")),
            );
            return;
        }
        #[cfg(feature = "steam")]
        LaunchType::SteamAppInfo => {
            steam::show_steam_app_info(steam_app_id);
            return;
        }
        _ => {}
    }

    let mut app = App::new();

    let external_control = match resources::external_control::start(&launch_profile) {
        Ok(control) => control,
        Err(error) => {
            eprintln!("External control was not started: {error}");
            std::process::exit(2);
        }
    };

    if launch_profile.ci_smoke_requested && !launch_profile.ci_smoke_enabled() {
        eprintln!("--ci-smoke requires --ci-smoke-report <path>");
        std::process::exit(2);
    }

    let storage = if launch_profile.ci_smoke_enabled() {
        match resources::file_storage::LocalFileStorage::ci_smoke_dir() {
            Some(storage) => storage,
            None => {
                eprintln!("--ci-smoke-report requires KEYSTONE_CI_SAVE_DIR");
                std::process::exit(2);
            }
        }
    } else {
        resources::file_storage::LocalFileStorage::default_dir()
    };
    let mut settings = GameSettings::load_or_default(&storage);

    let locale_id = if let Some(saved_locale) = &settings.locale {
        saved_locale.parse().unwrap_or_else(|_| langid!("en-US"))
    } else {
        let determined = determine_initial_locale();
        settings.locale = Some(determined.to_string());
        if let Err(e) = settings.persist(&storage) {
            warn!("Failed to persist determined locale: {}", e);
        }
        determined
    };

    let render_physics = launch_profile.render_physics;
    let ci_smoke_enabled = launch_profile.ci_smoke_enabled();

    app.insert_resource(Locale::new(locale_id).with_default(langid!("en-US")))
        .insert_resource(launch_profile)
        .add_systems(
            OnEnter(GameState::Reloading),
            |mut next_state: ResMut<NextState<GameState>>| {
                next_state.set(GameState::SelectStage);
            },
        );
    let external_server = if let Some((bridge, receiver, server)) = external_control {
        app.insert_resource(bridge)
            .insert_resource(receiver)
            .insert_resource(resources::external_control::ExternalControlState::default());
        Some(server)
    } else {
        None
    };

    #[cfg(target_os = "windows")]
    app.add_plugins(EmbeddedAssetPlugin {
        mode: bevy_embedded_assets::PluginMode::ReplaceDefault,
    });

    let mut asset_path = "assets".to_string();
    if cfg!(target_os = "macos")
        && let Ok(executable) = env::current_exe()
        && let Some(assets) = util::macos_bundle::asset_dir(&executable)
    {
        asset_path = assets.to_string_lossy().into_owned();
    }

    app.add_plugins((
        #[cfg(feature = "steam")]
        SteamPlugin::new(steam_app_id),
        StagePlugin,
        SettingsPlugin,
        DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_path,
                watch_for_changes_override: Some(true),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "keystone: call of cats".to_string(),
                    visible: false,
                    ..default()
                }),
                ..default()
            })
            .set(ImagePlugin::default_nearest()),
        scenes::stage::StagePhysicsPlugin,
        FluentPlugin,
    ));

    if render_physics {
        app.add_plugins(PhysicsDebugPlugin);
    }

    app.add_plugins(ScriptPlugin)
        .add_plugins(VisibilityPlugin)
        .add_systems(Startup, setup_camera)
        .add_plugins(DesignResolutionPlugin::new(
            1800.0,
            1200.0,
            Color::linear_rgb(0.0, 0.0, 0.0),
        ))
        .add_plugins(TiledPlugin::new("images/spa.png"))
        .add_plugins(AssetLoaderPlugin)
        .add_plugins(EguiPlugin::default())
        .add_plugins(ScenesPlugin)
        .add_plugins(VisualProgrammingPlugin)
        .add_systems(Update, resize_editor_buffers_system.after(setup))
        .add_systems(
            Update,
            flash_selected_stone_system.run_if(in_state(GameState::Stage)),
        )
        .init_resource::<resources::stone_type::StoneCapabilities>()
        .init_state::<GameState>();

    // Only CI smoke supplies a storage backend. Normal Steam launches must let
    // StagePlugin choose Steam Cloud when it is available.
    if ci_smoke_enabled {
        app.insert_resource(resources::file_storage::FileStorageResource::new(Arc::new(
            storage,
        )));
    }

    let exit = app.run();
    // The listener has no detached lifetime: shutdown joins its thread on game exit.
    // (The server resource is moved out before `run` and remains owned here.)
    if let Some(server) = external_server {
        server.stop();
    }
    if exit.is_error() {
        std::process::exit(1);
    }
}

/// The CI launch check succeeds only after the boot scene loaded its asset group
/// and transitioned into SelectStage. It intentionally does not claim that a
/// rendered frame was presented.
pub(crate) fn write_ci_smoke_report_and_exit(
    launch_profile: Res<LaunchProfile>,
    mut app_exit: MessageWriter<AppExit>,
) {
    if !launch_profile.ci_smoke_enabled() {
        return;
    }
    let Some(report_path) = &launch_profile.ci_smoke_report else {
        return;
    };

    let source_sha = env::var("GITHUB_SHA").unwrap_or_else(|_| "local".to_string());
    let report = format!(
        concat!(
            "{{\n",
            "  \"status\": \"ready\",\n",
            "  \"state\": \"SelectStage\",\n",
            "  \"assets_ready\": true,\n",
            "  \"source_sha\": \"{}\"\n",
            "}}\n"
        ),
        source_sha.replace('"', "")
    );

    let result = report_path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|_| fs::write(report_path, report));
    if let Err(error) = result {
        error!(
            "Failed to write CI smoke report {}: {error}",
            report_path.display()
        );
        app_exit.write(AppExit::error());
        return;
    }

    info!("CI smoke ready: assets loaded and SelectStage entered");
    app_exit.write(AppExit::Success);
}

fn determine_initial_locale() -> unic_langid::LanguageIdentifier {
    // Priority: ITCHIO_OFFICIAL_LOCALE > LANG > System Default (if accessible via some crate, but std::env is easier)
    let env_locale = std::env::var("ITCHIO_OFFICIAL_LOCALE")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_else(|_| "en-US".to_string());

    let short_code = env_locale.split(&['-', '_'][..]).next().unwrap_or("en");

    match short_code {
        "ja" => langid!("ja-JP"),
        "zh" => langid!("zh-Hans"), // Assuming Simplified Chinese for generic 'zh'
        _ => langid!("en-US"),
    }
}

fn setup_camera(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Projection::from(OrthographicProjection {
            scaling_mode: ScalingMode::WindowSize,
            ..OrthographicProjection::default_2d()
        }),
        ColorGrading::default(),
    ));
}
