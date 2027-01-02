mod audio;
mod goal;
mod obstacle;
mod place;
mod player;
mod schedule;
mod stone;
mod tiles;
mod ui;
mod viewport;

pub use viewport::rescale_stage_motion;

pub use {schedule::StageSystemSet, tiles::update_dynamic_solid};

use bevy::{
    ecs::system::SystemParam, prelude::*, render::view::ColorGrading, window::PrimaryWindow,
};
use bevy_fluent::prelude::Localization;
use keystone_blocks::VplState;

use super::components::*;

use crate::{
    MainCamera,
    resources::{
        asset_store::AssetStore,
        chunk_grammar_map::{self, Map, TileKind},
        design_resolution::{LetterboxOffsets, ScaledViewport},
        file_storage::FileStorageResource,
        player_physics::PlayerPhysicsParams,
        settings::GameSettings,
        stage_catalog::*,
        stage_progress::StageProgress,
        stage_scripts::StageScripts,
        tiled::TiledMapAssets,
    },
    scenes::{assets::AudioKey, stage::components::StageTile},
    util::localization::{localized_stage_name, tr, tr_with_args},
};
pub(crate) use audio::{StageAudioHandles, StageAudioState};

pub use goal::check_goal_completion;
pub use obstacle::*;
pub use place::{
    PlaceState, PlacedTile, StageGridMetrics, reset_placed_tiles, resolve_place_requests,
};
pub use player::*;
pub(crate) use stone::StoneCommandState;
pub use stone::{
    StoneAppendCommandMessage, StoneCommandMessage, StoneExternalOutcomeMessage,
    StonePlaceRequestMessage, StoneTickMessage, carry_riders_with_stone,
    handle_stone_append_messages, handle_stone_messages, reset_stone_position,
    update_stone_behavior,
};
use ui::StageTutorialOverlay;
pub use ui::{ScriptEditorState, handle_tutorial_overlay_input, tick_script_program, ui};

pub use tiles::restore_dug_tiles;

#[derive(Resource, Default)]
pub struct StageProgressionState {
    current_stage: Option<StageMeta>,
    pending_reload: bool,
}

impl StageProgressionState {
    pub fn current_map(&self) -> Map {
        let current_stage = self.current_stage.as_ref().expect("no current stage");
        let map = current_stage.load_map();
        for chunk in &map.placed_chunks {
            println!("- {}", chunk.id);
        }
        println!();
        chunk_grammar_map::print_ascii_map(&map);
        map
    }

    pub fn current_stage_id(&self) -> StageId {
        self.current_stage
            .as_ref()
            .map(|stage| stage.id.clone())
            .unwrap_or_default()
    }

    pub fn current_stage(&self) -> Option<&StageMeta> {
        self.current_stage.as_ref()
    }

    pub fn advance(&mut self, stage_catalog: &StageCatalog) -> bool {
        if self.current_stage.is_none() {
            return false;
        }

        let Some(next_stage) = stage_catalog.next_stage(&self.current_stage.as_ref().unwrap().id)
        else {
            return false;
        };

        self.current_stage = Some(next_stage.clone());
        self.pending_reload = true;
        true
    }

    pub fn select_stage(&mut self, stage: &StageMeta) {
        self.current_stage = Some(stage.clone());
        self.pending_reload = true;
    }

    pub fn clear_reload(&mut self) {
        self.pending_reload = false;
    }

    pub fn take_pending_reload(&mut self) -> bool {
        if self.pending_reload {
            self.pending_reload = false;
            true
        } else {
            false
        }
    }
}

type StageCleanupFilter = Or<(
    With<StageBackground>,
    With<Player>,
    With<PlayerGroundProbe>,
    With<StageDebugMarker>,
    With<Goal>,
)>;

fn compute_stage_root_translation(viewport: &ScaledViewport, window_size: Vec2) -> Vec3 {
    let translation = Vec2::new(
        viewport.center.x - window_size.x * 0.5,
        viewport.center.y - window_size.y * 0.5,
    );
    Vec3::new(translation.x, translation.y, 1.0)
}

pub(crate) fn spawn_stage(
    commands: &mut Commands,
    transform: Transform,
    map_assets: &TiledMapAssets,
    map: &Map,
    viewport: &ScaledViewport,
    asset_store: &AssetStore,
    asset_server: &AssetServer,
    atlas_layouts: &mut Assets<TextureAtlasLayout>,
    physics: &PlayerPhysicsParams,
) -> Entity {
    let stage_root = commands
        .spawn((
            StageRoot,
            transform,
            Visibility::Visible,
            GlobalTransform::default(),
        ))
        .id();

    populate_stage_contents(
        commands,
        stage_root,
        map_assets,
        map,
        viewport,
        asset_store,
        asset_server,
        atlas_layouts,
        physics,
    );

    stage_root
}

fn populate_stage_contents(
    commands: &mut Commands,
    stage_root: Entity,
    tiled_map_assets: &TiledMapAssets,
    map: &Map,
    viewport: &ScaledViewport,
    asset_store: &AssetStore,
    asset_server: &AssetServer,
    atlas_layouts: &mut Assets<TextureAtlasLayout>,
    physics: &PlayerPhysicsParams,
) {
    tiles::spawn_tiles(commands, stage_root, tiled_map_assets, map, viewport);

    let tile_size = Vec2::new(16.0, 16.0);
    let viewport_size = viewport.size;
    let (real_tile_size, scale) =
        tiled_map_assets.scaled_tile_size_and_scale(viewport_size, tile_size);
    commands.insert_resource(StageGridMetrics {
        local_tile_size: real_tile_size,
        viewport_size,
        sprite_scale: scale,
        map_size: map.map_size,
        boundary_margin: map.boundary_margin,
    });
    commands.insert_resource(PlaceState::new(map.place_limit));

    let player_position = map.tile_position(TileKind::PlayerSpawn);
    info!("Spawning player at tile position {:?}", player_position);
    player::spawn_player(
        commands,
        stage_root,
        asset_store,
        tile_position_to_world(
            player_position,
            real_tile_size,
            viewport_size,
            scale,
            physics.spawn_y_offset,
        ),
        viewport.scale,
        physics,
    );

    let stone_positions = map.tile_positions_multiple(TileKind::Stone);

    for (index, stone_pos) in stone_positions.into_iter().enumerate() {
        let world_pos =
            tile_position_to_world(stone_pos, real_tile_size, viewport_size, scale, 0.0);

        stone::spawn_stone(
            commands,
            stage_root,
            asset_server,
            atlas_layouts,
            world_pos,
            map.stone_type,
            map.dig_limit,
            stone::STONE_STEP_DISTANCE,
            index,
        );
    }

    let mut obstacle_random = map.simulation_seed.map(obstacle::ObstacleRandom::new);
    map.tile_positions(TileKind::Obstacle)
        .iter()
        .for_each(|&obstacle_position| {
            let (x, y) = obstacle_position;
            obstacle::spawn_obstacle(
                commands,
                stage_root,
                asset_server,
                atlas_layouts,
                tile_position_to_world(
                    (x as f32, y as f32 - 0.3),
                    real_tile_size,
                    viewport_size,
                    scale,
                    0.0,
                ),
                obstacle_random.as_mut(),
            );
        });

    if let Some(random) = obstacle_random {
        commands.insert_resource(random);
    } else {
        commands.remove_resource::<obstacle::ObstacleRandom>();
    }

    map.tile_positions(TileKind::Goal)
        .iter()
        .for_each(|&goal_position| {
            let (x, y) = goal_position;
            goal::spawn_goal(
                commands,
                stage_root,
                tiled_map_assets,
                viewport,
                tile_position_to_world(
                    (x as f32, y as f32),
                    real_tile_size,
                    viewport_size,
                    scale,
                    2.0,
                ),
            );
        });
}

fn tile_position_to_world(
    tile_pos: (f32, f32),
    tile_size: Vec2,
    viewport_size: Vec2,
    scale: f32,
    adjust_y: f32,
) -> (f32, f32, f32) {
    (
        (tile_pos.0 + 0.5) * tile_size.x - viewport_size.x / 2.0,
        (tile_pos.1 + 0.5) * tile_size.y - adjust_y - viewport_size.y / 2.0,
        scale,
    )
}

fn cleanup_stage_entities(
    commands: &mut Commands,
    stage_roots: &Query<Entity, With<StageRoot>>,
    query: &Query<Entity, StageCleanupFilter>,
    tiles: &Query<Entity, With<StageTile>>,
    stones: &Query<Entity, With<StoneRune>>,
    tutorial_overlays: &Query<Entity, With<StageTutorialOverlay>>,
) {
    for entity in stage_roots.iter() {
        if let Ok(mut entity_cmd) = commands.get_entity(entity) {
            // Remove the entire stage subtree to avoid leaving behind child sensors/colliders.
            entity_cmd.try_despawn();
        }
    }

    for entity in query.iter() {
        if let Ok(mut entity_cmd) = commands.get_entity(entity) {
            entity_cmd.try_despawn();
        }
    }

    for entity in tiles.iter() {
        if let Ok(mut entity_cmd) = commands.get_entity(entity) {
            entity_cmd.try_despawn();
        }
    }

    for entity in stones.iter() {
        if let Ok(mut entity_cmd) = commands.get_entity(entity) {
            entity_cmd.try_despawn();
        }
    }

    for entity in tutorial_overlays.iter() {
        if let Ok(mut entity_cmd) = commands.get_entity(entity) {
            entity_cmd.try_despawn();
        }
    }
}
#[derive(SystemParam)]
pub struct StageSetupParams<'w, 's> {
    asset_store: Res<'w, AssetStore>,
    physics: Res<'w, PlayerPhysicsParams>,
    tiled_map_assets: Res<'w, TiledMapAssets>,
    viewport: Res<'w, ScaledViewport>,
    letterbox_offsets: Res<'w, LetterboxOffsets>,
    asset_server: Res<'w, AssetServer>,
    atlas_layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    window_query: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    progress: Option<ResMut<'w, StageProgress>>,
    progression: ResMut<'w, StageProgressionState>,
    editor_state: Option<ResMut<'w, ScriptEditorState>>,
    vpl_state: ResMut<'w, VplState>,
    audio_handles: Option<Res<'w, StageAudioHandles>>,
    audio_state: Option<ResMut<'w, StageAudioState>>,
    localization: Res<'w, Localization>,
}

#[derive(Resource)]
pub struct PendingTutorial {
    pub dialog: ui::TutorialDialog,
}

pub fn tick_pending_tutorial(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    pending_tutorial: Option<ResMut<PendingTutorial>>,
    asset_store: Res<AssetStore>,
    localization: Option<Res<Localization>>,
    letterbox_offsets: Option<Res<LetterboxOffsets>>,
) {
    let Some(pending) = pending_tutorial else {
        return;
    };

    if !keys.just_pressed(KeyCode::Enter) {
        return;
    }

    let Some(local) = localization else {
        return;
    };
    let Some(offsets) = letterbox_offsets else {
        return;
    };

    ui::spawn_tutorial_overlay(
        &mut commands,
        asset_store.as_ref(),
        local.as_ref(),
        &pending.dialog,
        offsets.as_ref(),
    );

    commands.remove_resource::<PendingTutorial>();
}

pub fn resize_editor_buffers_system(
    stone_query: Query<&StoneIndex>,
    editor_state_opt: Option<ResMut<ScriptEditorState>>,
    progression: Res<StageProgressionState>,
    settings: Res<GameSettings>,
    stage_scripts: Option<Res<StageScripts>>,
) {
    let Some(mut editor_state) = editor_state_opt else {
        return;
    };

    let stone_count = stone_query.iter().count();
    if stone_count == 0 {
        return;
    }

    if editor_state.buffers.len() == stone_count {
        return;
    }

    let current_stage_id = progression.current_stage_id();
    let current_lang = settings.script_language;
    let saved_codes = stage_scripts
        .as_ref()
        .and_then(|scripts| scripts.stage_codes(current_lang, &current_stage_id))
        .map(|slice| slice.to_vec());

    editor_state.resize_buffers(stone_count, saved_codes.as_deref());
}

pub fn flash_selected_stone_system(
    editor_state_opt: Option<Res<ScriptEditorState>>,
    time: Res<Time>,
    mut stone_query: Query<(&StoneIndex, &mut Sprite)>,
) {
    let Some(editor_state) = editor_state_opt else {
        return;
    };

    let is_running = editor_state
        .active_programs
        .iter()
        .any(|prog| prog.is_some());

    let stone_count = stone_query.iter().count();

    if is_running || stone_count == 1 {
        for (_, mut sprite) in stone_query.iter_mut() {
            sprite.color = Color::WHITE;
        }
        return;
    }

    let selected = editor_state.selected_idx;

    let speed = 6.0;
    let pulse = (time.elapsed_secs() * speed).sin() * 0.4 + 0.6;

    for (stone_index, mut sprite) in stone_query.iter_mut() {
        if stone_index.0 == selected {
            sprite.color = Color::LinearRgba(LinearRgba {
                red: pulse,
                green: pulse,
                blue: pulse,
                alpha: 1.0,
            });
        } else {
            sprite.color = Color::WHITE;
        }
    }
}

fn reset_vpl_for_stage(state: &mut VplState) {
    // Stone indices and code can be identical across different stages.
    let visible = state.is_visible;
    *state = VplState::default();
    state.is_visible = visible;
}

pub fn setup(mut commands: Commands, mut params: StageSetupParams) {
    reset_vpl_for_stage(&mut params.vpl_state);
    let current_stage_id = params.progression.current_stage_id();
    if let Some(progress) = params.progress.as_deref_mut() {
        progress.last_played_stage_id = Some(current_stage_id.clone());
    }
    match params.editor_state.as_deref_mut() {
        Some(editor) => {
            editor.set_tutorial_for_stage(&current_stage_id);
            editor.set_command_help_for_stage(&current_stage_id);
            editor.reset_run();
            editor.last_run_feedback = None;
            editor.buffers.clear();
        }
        None => ui::init_editor_state(&mut commands, &current_stage_id),
    }

    if params.audio_handles.is_none() {
        match (
            params.asset_store.audio(AudioKey::StonePush),
            params.asset_store.audio(AudioKey::StageClear),
        ) {
            (Some(stone_move), Some(stage_clear)) => {
                commands.insert_resource(StageAudioHandles::new(stone_move, stage_clear));
            }
            _ => warn!("Stage audio handles are not available in the asset store"),
        }
    }
    if let Some(audio_state) = params.audio_state.as_deref_mut() {
        audio_state.reset(&mut commands);
    } else {
        commands.insert_resource(StageAudioState::default());
    }

    let current_map = params.progression.current_map();
    commands.insert_resource(current_map.clone());

    let Some(window) = params.window_query.iter().next() else {
        warn!("Stage setup: primary window not available");
        return;
    };

    let stage_root_position =
        compute_stage_root_translation(params.viewport.as_ref(), window.resolution.size());
    spawn_stage(
        &mut commands,
        Transform::from_translation(stage_root_position)
            .with_scale(Vec3::splat(params.viewport.scale)),
        &params.tiled_map_assets,
        &current_map,
        params.viewport.as_ref(),
        params.asset_store.as_ref(),
        params.asset_server.as_ref(),
        params.atlas_layouts.as_mut(),
        &params.physics,
    );

    let tutorial_dialog = params
        .editor_state
        .as_ref()
        .and_then(|editor| editor.tutorial_dialog.clone())
        .or_else(|| ui::tutorial_dialog_for_stage(&current_stage_id));
    if let Some(dialog) = tutorial_dialog {
        commands.insert_resource(PendingTutorial {
            dialog: dialog.clone(),
        });

        ui::spawn_tutorial_start_hint(
            &mut commands,
            params.asset_store.as_ref(),
            params.localization.as_ref(),
            params.letterbox_offsets.as_ref(),
        );
    }

    params.progression.clear_reload();
}

pub fn cleanup(
    mut commands: Commands,
    stage_roots: Query<Entity, With<StageRoot>>,
    query: Query<Entity, StageCleanupFilter>,
    tiles: Query<Entity, With<StageTile>>,
    stones: Query<Entity, With<StoneRune>>,
    tutorial_overlays: Query<Entity, With<StageTutorialOverlay>>,
    audio_state: Option<ResMut<StageAudioState>>,
) {
    if let Some(mut audio_state) = audio_state {
        audio_state.stop_push_loop(&mut commands);
    }
    cleanup_stage_entities(
        &mut commands,
        &stage_roots,
        &query,
        &tiles,
        &stones,
        &tutorial_overlays,
    );
    commands.remove_resource::<StageAudioState>();
}

pub fn advance_stage_if_cleared(
    mut progression: ResMut<StageProgressionState>,
    mut editor_state: ResMut<ScriptEditorState>,
    mut progress: ResMut<StageProgress>,
    stage_scripts: Option<Res<StageScripts>>,
    storage: Option<Res<FileStorageResource>>,
    stage_catalog: Res<StageCatalog>,
    localization: Res<Localization>,
    players: Query<(Entity, Has<PlayerGoalDescent>), With<Player>>,
    mut commands: Commands,
) {
    if !editor_state.stage_cleared || players.iter().any(|(_, descending)| descending) {
        return;
    }

    if let (Some(scripts), Some(storage)) = (stage_scripts.as_ref(), storage.as_ref())
        && let Err(err) = scripts.persist(storage.backend().as_ref())
    {
        warn!("Stage clear: failed to save scripts: {err}");
    }

    // Persist completion even at the catalog end so appended stages can unlock.
    progress.clear(progression.current_stage_id());
    editor_state.reset_run();

    if progression.advance(&stage_catalog) {
        let stage_label = progression
            .current_stage()
            .map(|stage| localized_stage_name(&localization, stage))
            .unwrap_or_default();
        editor_state.last_run_feedback = Some(tr_with_args(
            &localization,
            "stage-ui-feedback-advance",
            &[("stage", stage_label.as_str())],
        ));
        info!("Advancing to next stage");
    } else {
        info!("No more stages to advance to");
        // Unlike an advance, the popup keeps this stage alive. Retire the
        // descending player before rendering or physics can move it again.
        // Replay and stage selection both spawn a fresh player.
        for (entity, _) in &players {
            commands.entity(entity).despawn();
        }
        editor_state.stage_clear_popup_open = true;
        editor_state.last_run_feedback = Some(tr(&localization, "stage-ui-feedback-complete"));
    }

    progress.last_played_stage_id = Some(progression.current_stage_id());
}

#[derive(SystemParam)]
pub struct StageReloadParams<'w, 's> {
    asset_store: Res<'w, AssetStore>,
    physics: Res<'w, PlayerPhysicsParams>,
    viewport: Res<'w, ScaledViewport>,
    letterbox_offsets: Res<'w, LetterboxOffsets>,
    asset_server: Res<'w, AssetServer>,
    atlas_layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    tiled_map_assets: Res<'w, TiledMapAssets>,
    window_query: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    progression: ResMut<'w, StageProgressionState>,
    storage: Option<Res<'w, FileStorageResource>>,
    stage_roots: Query<'w, 's, Entity, With<StageRoot>>,
    query: Query<'w, 's, Entity, StageCleanupFilter>,
    tiles: Query<'w, 's, Entity, With<StageTile>>,
    stones: Query<'w, 's, Entity, With<StoneRune>>,
    tutorial_overlays: Query<'w, 's, Entity, With<StageTutorialOverlay>>,
    editor_state: Option<ResMut<'w, ScriptEditorState>>,
    vpl_state: ResMut<'w, VplState>,
    localization: Res<'w, Localization>,
    audio_state: Option<ResMut<'w, StageAudioState>>,
    stage_scripts: Option<Res<'w, StageScripts>>,
    external_control: Option<ResMut<'w, crate::resources::external_control::ExternalControlState>>,
    external_bridge: Option<Res<'w, crate::resources::external_control::ExternalControlBridge>>,
    external_receiver: Option<Res<'w, crate::resources::external_control::ExternalControlReceiver>>,
}

pub fn reload_stage_if_needed(mut commands: Commands, mut params: StageReloadParams) {
    if !params.progression.take_pending_reload() {
        return;
    }
    reset_vpl_for_stage(&mut params.vpl_state);
    if let Some(control) = params.external_control.as_deref_mut() {
        crate::resources::external_control::invalidate_external_state(
            control,
            params.external_bridge.as_deref(),
            params.external_receiver.as_deref(),
        );
    }

    let stage_id = params.progression.current_stage_id();
    let stage_label = params
        .progression
        .current_stage()
        .map(|stage| localized_stage_name(&params.localization, stage))
        .unwrap_or_default();
    let current_map = params.progression.current_map();

    if let (Some(scripts), Some(storage)) = (params.stage_scripts.as_ref(), params.storage.as_ref())
        && scripts.is_changed()
        && let Err(err) = scripts.persist(storage.backend().as_ref())
    {
        warn!("Stage reload: failed to save scripts: {err}");
    }

    cleanup_stage_entities(
        &mut commands,
        &params.stage_roots,
        &params.query,
        &params.tiles,
        &params.stones,
        &params.tutorial_overlays,
    );

    if let Some(audio_state) = params.audio_state.as_deref_mut() {
        audio_state.reset(&mut commands);
    } else {
        commands.insert_resource(StageAudioState::default());
    }

    let Some(window) = params.window_query.iter().next() else {
        warn!("Stage reload: primary window not available");
        return;
    };

    let stage_root_position =
        compute_stage_root_translation(params.viewport.as_ref(), window.resolution.size());
    spawn_stage(
        &mut commands,
        Transform::from_translation(stage_root_position)
            .with_scale(Vec3::splat(params.viewport.scale)),
        &params.tiled_map_assets,
        &current_map,
        params.viewport.as_ref(),
        params.asset_store.as_ref(),
        params.asset_server.as_ref(),
        params.atlas_layouts.as_mut(),
        &params.physics,
    );

    if let Some(editor) = params.editor_state.as_deref_mut() {
        info!("Setting up editor state for reloaded stage");
        editor.reset_run();
        editor.set_tutorial_for_stage(&stage_id);
        editor.set_command_help_for_stage(&stage_id);
        editor.buffers.clear();
        editor.last_run_feedback = Some(tr_with_args(
            &params.localization,
            "stage-ui-feedback-start",
            &[("stage", stage_label.as_str())],
        ));
    }

    let tutorial_dialog = params
        .editor_state
        .as_ref()
        .and_then(|editor| editor.tutorial_dialog.clone())
        .or_else(|| ui::tutorial_dialog_for_stage(&stage_id));
    if let Some(dialog) = tutorial_dialog {
        ui::spawn_tutorial_overlay(
            &mut commands,
            params.asset_store.as_ref(),
            params.localization.as_ref(),
            &dialog,
            params.letterbox_offsets.as_ref(),
        );
    }
}

pub fn update_stage_root(
    viewport: Res<ScaledViewport>,
    window_query: Query<&Window, With<PrimaryWindow>>,
    mut stage_root: Query<(&StageRoot, &mut Transform)>,
) {
    if !viewport.is_changed() {
        return;
    }

    let Some(window) = window_query.iter().next() else {
        return;
    };

    let Some((_root, mut transform)) = stage_root.iter_mut().next() else {
        return;
    };

    let window_size = window.resolution.size();
    let translation = compute_stage_root_translation(&viewport, window_size);

    apply_stage_root_viewport(&mut transform, translation, viewport.scale);
}

/// Shared viewport transform operation; the headless viewport stays centered.
pub(crate) fn apply_stage_root_viewport(transform: &mut Transform, translation: Vec3, scale: f32) {
    transform.translation = translation;
    transform.scale = Vec3::splat(scale);
}

const DISABLED_SCENE_SATURATION: f32 = 0.01;
const SATURATION_EPSILON: f32 = 0.005;

pub fn update_stage_color_grading(
    editor_state: Option<Res<ScriptEditorState>>,
    mut camera_query: Query<&mut ColorGrading, With<MainCamera>>,
) {
    let Some(mut color_grading) = camera_query.iter_mut().next() else {
        return;
    };

    let controls_enabled = editor_state
        .as_ref()
        .map(|state| state.controls_enabled)
        .unwrap_or(true);

    let target_saturation = if controls_enabled {
        1.0
    } else {
        DISABLED_SCENE_SATURATION
    };

    if (color_grading.global.post_saturation - target_saturation).abs() > SATURATION_EPSILON {
        color_grading.global.post_saturation = target_saturation;
    }

    for section in color_grading.all_sections_mut() {
        if (section.saturation - target_saturation).abs() > SATURATION_EPSILON {
            section.saturation = target_saturation;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{
        external_control::{self, ExternalControlState},
        launch_profile::LaunchProfile,
    };
    use bevy_ecs::system::RunSystemOnce;

    #[test]
    fn advancing_from_last_catalog_stage_keeps_current_stage() {
        let catalog = StageCatalog::load_from_assets();
        let last = catalog.stages.last().unwrap();
        let mut progression = StageProgressionState::default();
        progression.select_stage(last);
        progression.clear_reload();

        assert!(!progression.advance(&catalog));
        assert_eq!(progression.current_stage_id(), last.id);
        assert!(!progression.take_pending_reload());
    }

    fn clear_stage(catalog: &StageCatalog, stage: &StageMeta) -> World {
        let mut progression = StageProgressionState::default();
        progression.select_stage(stage);
        progression.clear_reload();
        let mut world = World::new();
        world.insert_resource(progression);
        world.insert_resource(ScriptEditorState {
            stage_cleared: true,
            controls_enabled: true,
            pending_player_reset: true,
            ..default()
        });
        world.insert_resource(StageProgress::default());
        world.insert_resource(catalog.clone());
        // Without locale assets, tr returns the message key.
        world.insert_resource(Localization::new());
        world.run_system_once(advance_stage_if_cleared).unwrap();
        world
    }

    #[test]
    fn clearing_catalog_stages_sets_feedback_and_unlocks_next_id() {
        let catalog = StageCatalog::load_from_assets();
        for stage in catalog.iter() {
            let world = clear_stage(&catalog, stage);
            let editor = world.resource::<ScriptEditorState>();
            let progression = world.resource::<StageProgressionState>();
            let expected_feedback = if let Some(next) = catalog.next_stage(&stage.id) {
                assert_eq!(progression.current_stage_id(), next.id);
                assert!(progression.pending_reload);
                assert!(!editor.stage_clear_popup_open);
                "stage-ui-feedback-advance"
            } else {
                assert_eq!(progression.current_stage_id(), stage.id);
                assert!(!progression.pending_reload);
                assert!(editor.stage_clear_popup_open);
                "stage-ui-feedback-complete"
            };
            assert_eq!(editor.last_run_feedback.as_deref(), Some(expected_feedback));
            assert!(!editor.controls_enabled);
            assert!(!editor.pending_player_reset);
            assert!(!editor.stage_cleared);
            let progress = world.resource::<StageProgress>();
            assert_eq!(
                progress.last_played_stage_id.as_ref(),
                Some(&progression.current_stage_id())
            );
            assert_eq!(progress.cleared, [stage.id.clone()].into());
        }
    }

    #[test]
    fn final_clear_does_not_unlock_missing_or_unpublished_stages() {
        let catalog = StageCatalog::load_from_assets();
        let last = catalog.stages.last().unwrap();
        let mut categories = catalog.categories;
        let last_id = last.id.clone();
        let mut draft = last.clone();
        draft.id = "draft".into();
        draft.published = false;
        draft.unlocked = false;
        // Keep the same final stage in both builds, even when the draft is visible.
        categories.insert(
            0,
            StageCategory {
                id: "preview".into(),
                unlock_after: Some(last_id.clone()),
                stages: vec![draft.clone()],
            },
        );
        let catalog = StageCatalog::new(categories);
        assert_eq!(
            catalog.stage_by_id(&draft.id).is_some(),
            cfg!(feature = "experimental")
        );
        assert!(catalog.next_stage(&last_id).is_none());

        let world = clear_stage(&catalog, catalog.stage_by_id(&last_id).unwrap());
        let progress = world.resource::<StageProgress>();
        assert_eq!(progress.cleared, [last_id].into());
        assert!(!progress.is_unlocked(&catalog, &"missing".into()));
        assert!(!progress.is_unlocked(&catalog, &draft.id));
    }

    #[test]
    fn stage_reset_discards_vpl_blocks_and_sync_but_preserves_visibility() {
        for visible in [false, true] {
            let mut state = VplState::default();
            state.is_visible = visible;
            state.load_code(0, "");
            // An invalid edit that cannot be written back to the empty source.
            state
                .blocks
                .push(keystone_lang::Statement::Print(keystone_lang::Expr::Var(
                    "invalid name".into(),
                )));
            assert_eq!(
                state.sync_status(),
                &keystone_blocks::CodeSyncStatus::Synced
            );
            assert!(!state.blocks.is_empty());

            reset_vpl_for_stage(&mut state);

            assert!(state.blocks.is_empty());
            assert_eq!(
                state.sync_status(),
                &keystone_blocks::CodeSyncStatus::NotLoaded
            );
            assert_eq!(state.is_visible, visible);
        }
    }

    fn stage_setup_app() -> App {
        let mut app = App::new();
        app.add_plugins(AssetPlugin::default())
            .init_asset::<TextureAtlasLayout>()
            .init_resource::<VplState>()
            .insert_resource(PlayerPhysicsParams::embedded())
            .insert_resource(AssetStore::default())
            .insert_resource(ScaledViewport::new(Vec2::ONE))
            .insert_resource(LetterboxOffsets::default())
            .insert_resource(TiledMapAssets {
                tileset: crate::resources::tiled::Tileset { image: None },
            })
            .insert_resource(Localization::new());
        app
    }

    #[test]
    fn entering_a_stage_from_selection_discards_previous_feedback() {
        let catalog = StageCatalog::load_from_assets();
        let mut app = stage_setup_app();
        let world = app.world_mut();
        world.init_resource::<StageProgressionState>();
        world.init_resource::<ScriptEditorState>();
        for (id, feedback) in [
            ("move-01", "stage-ui-feedback-complete"),
            ("move-01", "stage-ui-feedback-stopped"),
            ("move-02", "stage-ui-feedback-stopped"),
            ("move-01", "error"),
        ] {
            world
                .resource_mut::<StageProgressionState>()
                .select_stage(catalog.stage_by_id(&id.into()).unwrap());
            let mut editor = world.resource_mut::<ScriptEditorState>();
            editor.last_run_feedback = Some(feedback.into());
            editor.reset_run();
            assert_eq!(editor.last_run_feedback.as_deref(), Some(feedback));
            world.run_system_once(setup).unwrap();
            assert!(
                world
                    .resource::<ScriptEditorState>()
                    .last_run_feedback
                    .is_none()
            );
        }
    }

    #[test]
    fn reload_system_invalidates_external_ownership_before_rebuilding_the_stage() {
        let profile = LaunchProfile {
            external_control: true,
            external_control_port: Some(0),
            external_control_token: Some("test-token".into()),
            ..LaunchProfile::default()
        };
        let (bridge, receiver, server) = external_control::start(&profile).unwrap().unwrap();
        let mut progression = StageProgressionState::default();
        progression.select_stage(
            StageCatalog::load_from_assets()
                .stage_by_id(&"move-01".into())
                .unwrap(),
        );
        let mut external_state = ExternalControlState::default();
        external_state.generation = 9;
        external_state.owner = true;

        let mut app = stage_setup_app();
        app.insert_resource(progression)
            .insert_resource(bridge)
            .insert_resource(receiver)
            .insert_resource(external_state);

        app.world_mut()
            .run_system_once(reload_stage_if_needed)
            .unwrap();

        let control = app.world().resource::<ExternalControlState>();
        assert_eq!(control.generation, 10);
        assert!(!control.owner);
        server.stop();
    }
}
