use avian2d::prelude::*; // Import all avian2d prelude items including SpatialQuery, LayerMask, CollidingEntities
use bevy::{input::ButtonInput, prelude::*};
use bevy_ecs::system::SystemParam;
use bevy_egui::{
    EguiContexts,
    egui::{
        self, Align2, FontFamily::Monospace, FontFamily::Proportional, FontId, FontSelection, Id,
        Layout, RichText, TextFormat, TextStyle, text::LayoutJob,
    },
};
use bevy_fluent::prelude::Localization;
use std::collections::HashSet;

use super::stone::StoneCommandState;
use crate::scenes::stage::systems::StageProgressionState;
use crate::{
    resources::{
        asset_store::AssetStore,
        design_resolution::LetterboxOffsets,
        external_control::{ExternalControlBridge, ExternalControlState},
        file_storage::FileStorageResource,
        game_state::GameState,
        script_engine::{Language, ScriptExecutor},
        settings::GameSettings,
        stage_catalog::StageId,
        stage_scripts::StageScripts,
        stone_type::{StoneCapabilities, StoneType},
    },
    scenes::{
        assets::FontKey,
        audio::{AudioHandles, play_ui_click},
        stage::{components::*, systems::*},
    },
    util::{
        code_text::tidy_typed_code,
        localization::{
            VplTexts, localized_stage_name, script_error_message, tr, tr_or, tr_with_args,
        },
        script_types::{
            PLAYER_TOUCHED_STATE_KEY, RAND_STATE_KEY, ScriptProgram, ScriptState, ScriptStateValue,
        },
    },
};
use rand::RngExt;

#[derive(Clone, Debug)]
pub struct TutorialDialog {
    pub body_key: String,
}

impl TutorialDialog {
    fn new(body_key: String) -> Self {
        Self { body_key }
    }
}

#[derive(Component)]
pub struct StageTutorialOverlay;

#[derive(Component)]
pub struct StageTutorialHint;

#[derive(Component)]
pub struct TutorialOverlayPanel {
    chunks: Vec<String>,
    current_chunk: usize,
    body_entity: Entity,
}

impl TutorialOverlayPanel {
    fn has_next(&self) -> bool {
        self.current_chunk + 1 < self.chunks.len()
    }

    fn next_is_last(&self) -> bool {
        self.current_chunk + 1 == self.chunks.len()
    }

    fn advance(&mut self) -> bool {
        if self.has_next() {
            self.current_chunk += 1;
            true
        } else {
            false
        }
    }

    fn current_text(&self) -> &str {
        self.chunks
            .get(self.current_chunk)
            .map(String::as_str)
            .unwrap_or("")
    }
}

#[derive(Clone, Debug)]
pub struct CommandHelpDialog {
    title_key: &'static str,
    entry: String,
    is_open: bool,
}

impl CommandHelpDialog {
    fn new(title_key: &'static str, entry: String) -> Self {
        Self {
            title_key,
            entry,
            is_open: false,
        }
    }
}

const BASE_EDITOR_FONT_SIZE: f32 = 10.0;
const FONT_OFFSET_STEP: f32 = 1.0;
const FONT_OFFSET_MIN: f32 = -6.0;
const FONT_OFFSET_MAX: f32 = 0.0;

const MIN_EDITOR_HEIGHT: f32 = 160.0;

fn editor_height(remaining: f32, help_height: f32, item_spacing: f32) -> f32 {
    let gap = if help_height > 0.0 { item_spacing } else { 0.0 };
    (remaining - help_height - gap).max(MIN_EDITOR_HEIGHT)
}

fn scaled_panel_font_size(base: f32, offset: f32) -> f32 {
    ((base + offset).max(4.0)) * 2.0
}

fn show_vpl_in_panel(
    ui: &mut egui::Ui,
    vpl_state: &mut keystone_blocks::VplState,
    stone_idx: usize,
    code: &mut String,
    blocks: BlocksSetup<'_>,
    size: egui::Vec2,
    font_offset: f32,
    editing_locked: bool,
) -> bool {
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    if editing_locked {
        child.disable();
    }

    let body_size = scaled_panel_font_size(BASE_EDITOR_FONT_SIZE, font_offset);
    child.style_mut().text_styles = [
        (
            TextStyle::Heading,
            FontId::new(
                scaled_panel_font_size(BASE_EDITOR_FONT_SIZE + 2.0, font_offset),
                Proportional,
            ),
        ),
        (TextStyle::Body, FontId::new(body_size, Proportional)),
        (TextStyle::Monospace, FontId::new(body_size, Monospace)),
        (TextStyle::Button, FontId::new(body_size, Proportional)),
        (
            TextStyle::Small,
            FontId::new(
                scaled_panel_font_size(BASE_EDITOR_FONT_SIZE - 2.0, font_offset),
                Proportional,
            ),
        ),
    ]
    .into();

    keystone_blocks::show_vpl_for_code(
        &mut child,
        vpl_state,
        stone_idx,
        code,
        blocks.allowed_commands,
        blocks.language,
        blocks.texts,
    )
}

struct BlocksSetup<'a> {
    allowed_commands: Option<&'a HashSet<String>>,
    language: keystone_blocks::CodeLanguage,
    texts: &'a dyn keystone_blocks::Texts,
}

fn blocks_available(language: Language) -> bool {
    language == Language::Keystone || cfg!(feature = "experimental")
}

fn block_language(language: Language) -> keystone_blocks::CodeLanguage {
    match language {
        Language::Keystone => keystone_blocks::CodeLanguage::Keystone,
        Language::Rhai => keystone_blocks::CodeLanguage::Rhai,
    }
}

#[derive(Default)]
pub struct VplSwitchState {
    inspected: Option<(
        String,
        keystone_blocks::CodeLanguage,
        keystone_blocks::CodeInspection,
    )>,
    confirm_for_stone: Option<usize>,
}

impl VplSwitchState {
    fn inspect(
        &mut self,
        code: &str,
        language: keystone_blocks::CodeLanguage,
    ) -> keystone_blocks::CodeInspection {
        match &self.inspected {
            Some((cached_code, cached_language, inspection))
                if cached_code == code && *cached_language == language =>
            {
                inspection.clone()
            }
            _ => {
                let inspection = keystone_blocks::inspect_code(code, language);
                self.inspected = Some((code.to_owned(), language, inspection.clone()));
                inspection
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum VplOpen {
    Open,
    AskAboutComments,
    Blocked(keystone_blocks::Message),
}

fn vpl_open(inspection: keystone_blocks::CodeInspection) -> VplOpen {
    match inspection {
        keystone_blocks::CodeInspection::Representable {
            has_comments: false,
        } => VplOpen::Open,
        keystone_blocks::CodeInspection::Representable { has_comments: true } => {
            VplOpen::AskAboutComments
        }
        keystone_blocks::CodeInspection::Unrepresentable(reason) => VplOpen::Blocked(reason),
    }
}

#[derive(Resource)]
pub struct ScriptEditorState {
    pub buffers: Vec<String>,
    pub selected_idx: usize,
    pub last_action: Option<EditorMenuAction>,
    pub last_action_context: bool,
    pub last_run_feedback: Option<String>,
    pub active_programs: Vec<Option<Box<dyn ScriptProgram>>>,
    pub controls_enabled: bool,
    pub pending_player_reset: bool,
    pub stage_cleared: bool,
    pub stage_clear_popup_open: bool,
    pub tutorial_dialog: Option<TutorialDialog>,
    pub command_help: Option<CommandHelpDialog>,
    pub font_offset: f32,
}

impl Default for ScriptEditorState {
    fn default() -> Self {
        Self {
            buffers: Vec::new(),
            selected_idx: 0,
            last_action: None,
            last_action_context: false,
            last_run_feedback: None,
            active_programs: Vec::new(),
            controls_enabled: false,
            pending_player_reset: false,
            stage_cleared: false,
            stage_clear_popup_open: false,
            tutorial_dialog: None,
            command_help: None,
            font_offset: 0.0,
        }
    }
}

impl ScriptEditorState {
    pub(super) fn reset_run(&mut self) {
        self.controls_enabled = false;
        self.pending_player_reset = false;
        self.stage_cleared = false;
        self.stage_clear_popup_open = false;
        self.active_programs.clear();
    }

    fn return_to_stage_select(&mut self, next_state: &mut NextState<GameState>) {
        self.reset_run();
        next_state.set(GameState::SelectStage);
    }

    /// Replaces buffers for the spawned stones and keeps the selected stone valid.
    pub(crate) fn resize_buffers(&mut self, stone_count: usize, saved_codes: Option<&[String]>) {
        self.buffers = (0..stone_count)
            .map(|index| {
                saved_codes
                    .and_then(|codes| codes.get(index))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect();
        self.active_programs.clear();
        self.normalize_selected_idx();
    }

    pub(crate) fn normalize_selected_idx(&mut self) {
        if self.buffers.is_empty() {
            self.selected_idx = 0;
        } else {
            self.selected_idx = self.selected_idx.min(self.buffers.len() - 1);
        }
    }

    fn apply_action(&mut self, action: EditorMenuAction, context: bool) {
        self.last_action = Some(action);
        self.last_action_context = context;
    }

    pub fn set_tutorial_for_stage(&mut self, stage_id: &StageId) {
        self.tutorial_dialog = tutorial_dialog_for_stage(stage_id);
    }

    pub fn set_command_help_for_stage(&mut self, stage_id: &StageId) {
        self.command_help = command_help_for_stage(stage_id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorMenuAction {
    RunScript,
    DecreaseFont,
    IncreaseFont,
    ToggleCommandHelp,
}

impl EditorMenuAction {
    const ALL: [Self; 4] = [
        Self::DecreaseFont,
        Self::IncreaseFont,
        Self::RunScript,
        Self::ToggleCommandHelp,
    ];

    fn label_key(self, is_running: bool) -> &'static str {
        match self {
            Self::DecreaseFont => "stage-ui-menu-font-decrease",
            Self::IncreaseFont => "stage-ui-menu-font-increase",
            Self::RunScript if is_running => "stage-ui-menu-stop",
            Self::RunScript => "stage-ui-menu-run",
            Self::ToggleCommandHelp => "stage-ui-command-help-button",
        }
    }

    fn key_text(self) -> Option<&'static str> {
        match self {
            Self::DecreaseFont => Some("F1"),
            Self::IncreaseFont => Some("F2"),
            Self::RunScript => Some("F3"),
            Self::ToggleCommandHelp => Some("F4"),
        }
    }

    fn key(self) -> Option<egui::Key> {
        match self {
            Self::DecreaseFont => Some(egui::Key::F1),
            Self::IncreaseFont => Some(egui::Key::F2),
            Self::RunScript => Some(egui::Key::F3),
            Self::ToggleCommandHelp => Some(egui::Key::F4),
        }
    }
}

pub fn init_editor_state(commands: &mut Commands, stage_id: &StageId) {
    let mut editor_state = ScriptEditorState::default();
    editor_state.set_tutorial_for_stage(stage_id);
    editor_state.set_command_help_for_stage(stage_id);
    commands.insert_resource(editor_state);
}

#[derive(SystemParam)]
pub struct StageUIParams<'w, 's> {
    commands: Commands<'w, 's>,
    contexts: EguiContexts<'w, 's>,
    letterbox_offsets: ResMut<'w, LetterboxOffsets>,
    editor: ResMut<'w, ScriptEditorState>,
    external_control: Option<ResMut<'w, ExternalControlState>>,
    external_bridge: Option<Res<'w, ExternalControlBridge>>,
    script_executor: Res<'w, ScriptExecutor>,
    localization: Res<'w, Localization>,
    stone_writer: MessageWriter<'w, StoneCommandMessage>,
    next_state: ResMut<'w, NextState<GameState>>,
    audio: Res<'w, AudioHandles>,
    settings: Res<'w, GameSettings>,
    stage_scripts: ResMut<'w, StageScripts>,
    progression: ResMut<'w, StageProgressionState>,
    tutorial_overlays: Query<'w, 's, Entity, With<StageTutorialOverlay>>,
    stone_capabilities: Res<'w, StoneCapabilities>,
    place_state: Option<Res<'w, PlaceState>>,
    vpl_state: ResMut<'w, keystone_blocks::VplState>,
    stone_query: Query<
        'w,
        's,
        (
            Entity,
            &'static GlobalTransform,
            &'static StoneType,
            &'static StoneIndex,
        ),
        With<StoneRune>,
    >,
    file_storage: Res<'w, FileStorageResource>,
}

pub fn ui(
    params: StageUIParams,
    mut not_first: Local<bool>,
    mut vpl_switch: Local<VplSwitchState>,
) {
    let StageUIParams {
        mut commands,
        mut contexts,
        mut letterbox_offsets,
        mut editor,
        mut external_control,
        external_bridge,
        script_executor,
        localization,
        mut stone_writer,
        mut next_state,
        audio,
        settings,
        mut stage_scripts,
        mut progression,
        tutorial_overlays,
        stone_capabilities,
        place_state,
        stone_query,
        file_storage,
        mut vpl_state,
    } = params;

    let Ok(ctx) = contexts.ctx_mut() else {
        return;
    };
    // A run or edit during descent would consume stage_cleared before progression
    // and reset the player while PlayerGoalDescent still owns its transform.
    let clearing = editor.stage_cleared || editor.stage_clear_popup_open;
    let action_from_keys = if clearing {
        vpl_switch.confirm_for_stone = None;
        None
    } else {
        ctx.input(|input| {
            EditorMenuAction::ALL
                .into_iter()
                .find(|action| action.key().is_some_and(|key| input.key_pressed(key)))
        })
    };

    let screen_width = ctx.input(|input| input.content_rect().width());

    if !*not_first {
        ctx.global_style().text_styles.iter().for_each(|s| {
            info!("Text style: {:?} => {:?}", s.0, s.1);
        });
        *not_first = true;
    }
    set_stage_text_styles(ctx);

    let (min_width, max_width) = if screen_width.is_finite() && screen_width > 0.0 {
        (screen_width * 0.125, screen_width * 0.5)
    } else {
        (100.0, 300.0)
    };

    let stored_width = screen_width * 0.25;
    let default_width = if stored_width > 0.0 {
        stored_width.clamp(min_width, max_width)
    } else {
        ((min_width + max_width) * 0.5).clamp(min_width, max_width)
    };

    let content_rect = ctx.content_rect();
    let content_height = content_rect.height();
    let left = egui::Area::new(Id::new("stage-left"))
        .enabled(!clearing)
        .fixed_pos(content_rect.left_top())
        .default_size(egui::Vec2::new(default_width, content_height))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Resize::default()
                .default_width(default_width)
                .min_width(min_width)
                .max_width(max_width)
                .default_height(content_height)
                .min_height(content_height)
                .max_height(content_height)
                .resizable([true, false])
                .show(ui, |ui| {
                    ui.set_min_height(content_height);
                    egui::Frame {
                        fill: egui::Color32::from_rgb(0xe0, 0xe1, 0xe4),
                        inner_margin: egui::Margin::same(5),
                        stroke: egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(100, 100, 150)),
                        ..Default::default()
                    }
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                let back_label = tr(&localization, "stage-ui-back-to-title");
                if ui.button(back_label.as_str()).clicked() {
                    play_ui_click(&mut commands, &audio, &settings);

                    editor.return_to_stage_select(&mut next_state);
                }

                ui.separator();

                let mut pending_action = action_from_keys.map(|action| (action, false));

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    for action in EditorMenuAction::ALL {
                        let button_label =
                            tr(&localization, action.label_key(editor.controls_enabled));
                        let label = if let Some(key_text) = action.key_text() {
                            format!("{button_label} ({key_text})")
                        } else {
                            button_label
                        };
                        if ui.button(label).clicked() {
                            play_ui_click(&mut commands, &audio, &settings);
                            pending_action = Some((action, true));
                        }
                    }
                });

                if let Some((action, triggered_via_ui)) = pending_action {
                    if !triggered_via_ui {
                        play_ui_click(&mut commands, &audio, &settings);
                    }
                    let was_running = editor.controls_enabled;
                    let external_owner = external_control.as_ref().is_some_and(|control| control.owner);
                    let mut action_context_flag = false;
                    match action {
                        EditorMenuAction::RunScript => {
                            if external_owner {
                                if let (Some(control), Some(bridge)) =
                                    (external_control.as_deref_mut(), external_bridge.as_deref())
                                {
                                    crate::resources::external_control::stop_for_human(
                                        control,
                                        bridge,
                                        &mut editor,
                                    );
                                }
                                editor.last_run_feedback = Some(tr(&localization, "stage-ui-feedback-stopped"));
                                editor.stage_cleared = false;
                                editor.stage_clear_popup_open = false;
                            } else if was_running {
                                info!("Stopping script execution");
                                editor.controls_enabled = false;
                                editor.pending_player_reset = true;
                                editor.last_run_feedback =
                                    Some(tr(&localization, "stage-ui-feedback-stopped"));
                                editor.stage_cleared = false;
                                editor.stage_clear_popup_open = false;
                            } else {
                                hide_tutorial_overlays(&mut commands, &tutorial_overlays);
                                let language = settings.script_language;

                                let mut stones_info: Vec<(usize, StoneType)> = stone_query
                                    .iter()
                                    .map(|(_, _, type_, stone_idx)| (stone_idx.0, *type_)) // ★stone_idxからインデックスを取得
                                    .collect();

                                stones_info.sort_by_key(|(idx, _)| *idx);

                                editor.active_programs.clear();
                                script_executor.reset_signals();

                                let mut all_programs = Vec::new();
                                let mut compile_error = None;

                                for (idx, stone_type) in stones_info {
                                    let allowed_commands =
                                        stone_capabilities.get_capabilities(stone_type);

                                    let current_stone_code =
                                        editor.buffers.get(idx).cloned().unwrap_or_default();

                                    match script_executor.compile_step(
                                        language,
                                        vec![current_stone_code],
                                        allowed_commands,
                                    ) {
                                        Ok(mut single_programs) => {
                                            if let Some(p) = single_programs.pop() {
                                                all_programs.push(Some(p));
                                            } else {
                                                all_programs.push(None);
                                            }
                                        }
                                        Err(err) => {
                                            compile_error = Some(err);
                                            break;
                                        }
                                    }
                                }

                                match compile_error {
                                    None => {
                                        info!(
                                            "Starting script execution for all stones:\n{:?}",
                                            editor.buffers
                                        );

                                        if let Err(err) =
                                            stage_scripts.persist(file_storage.backend().as_ref())
                                        {
                                            warn!("Failed to persist stage scripts on run: {err}");
                                        }

                                        stone_writer
                                            .write(StoneCommandMessage { commands: vec![] });

                                        editor.active_programs = all_programs;

                                        editor.last_run_feedback = Some(tr(
                                            &localization,
                                            "stage-ui-feedback-step-started",
                                        ));
                                        editor.controls_enabled = true;
                                        editor.pending_player_reset = true;
                                        editor.stage_cleared = false;
                                        editor.stage_clear_popup_open = false;
                                    }
                                    Some(err) => {
                                        editor.active_programs.clear();
                                        editor.last_run_feedback =
                                            Some(script_error_message(&localization, &err));
                                        info!("Script compilation error: {}", err);
                                        editor.controls_enabled = false;
                                        editor.pending_player_reset = false;
                                        editor.stage_cleared = false;
                                        editor.stage_clear_popup_open = false;
                                        warn!("Failed to compile script: {}", err);
                                    }
                                }
                            }
                            action_context_flag = was_running;
                        }
                        EditorMenuAction::DecreaseFont => {
                            editor.font_offset = (editor.font_offset - FONT_OFFSET_STEP)
                                .clamp(FONT_OFFSET_MIN, FONT_OFFSET_MAX);
                        }
                        EditorMenuAction::IncreaseFont => {
                            editor.font_offset = (editor.font_offset + FONT_OFFSET_STEP)
                                .clamp(FONT_OFFSET_MIN, FONT_OFFSET_MAX);
                        }
                        EditorMenuAction::ToggleCommandHelp => {
                            if let Some(help) = editor.command_help.as_mut() {
                                help.is_open = !help.is_open;
                                action_context_flag = help.is_open;
                            }
                        }
                    }
                    editor.apply_action(action, action_context_flag);
                }

                if let Some(action) = editor.last_action {
                    info!("Editor action: {:?}", action);
                    // let status = tr(&localization, action.status_key(editor.last_action_context));
                    // ui.label(status);
                    editor.last_action = None;
                }

                if let Some(feedback) = &editor.last_run_feedback {
                    ui.label(feedback);
                }

                if let Some(place_state) = place_state.as_ref() {
                    let remaining = place_state
                        .remaining
                        .map(|count| count.to_string())
                        .unwrap_or_else(|| tr(&localization, "stage-ui-place-unlimited"));
                    ui.label(tr_with_args(
                        &localization,
                        "stage-ui-place-remaining",
                        &[("count", remaining.as_str())],
                    ));
                }

                ui.separator();

                let mut available_size = ui.available_size();
                if !available_size.x.is_finite() {
                    available_size.x = ui.max_rect().width();
                }
                if !available_size.y.is_finite() {
                    available_size.y = ui.max_rect().height();
                }

                // Animate the help drawer so it grows from the bottom when opened.
                let help_is_open = editor
                    .command_help
                    .as_ref()
                    .is_some_and(|help| help.is_open);
                let help_anim = ui
                    .ctx()
                    .animate_bool(Id::new("command-help-open"), help_is_open);
                let help_target_height = 220.0;
                let help_height = help_anim * help_target_height;

                let font_size = scaled_panel_font_size(BASE_EDITOR_FONT_SIZE, editor.font_offset);
                let editing_locked = editor.controls_enabled || clearing;

                let mut text_edit_response = None;
                let mut text_before_edit: Option<String> = None;
                let mut vpl_code_changed = false;
                let stone_count = editor.buffers.len();
                editor.normalize_selected_idx();
                let idx = editor.selected_idx;

                if stone_count != 1 {
                    ui.horizontal(|ui| {
                        for idx in 0..stone_count {
                            let button_text = if editor.selected_idx == idx {
                                format!("[Stone {}]", idx + 1)
                            } else {
                                format!("Stone {}", idx + 1)
                            };

                            if ui.button(button_text).clicked() {
                                editor.selected_idx = idx;
                            }
                        }
                    });
                }

                let vpl_available = blocks_available(settings.script_language);
                if !vpl_available {
                    vpl_state.is_visible = false;
                    vpl_switch.confirm_for_stone = None;
                }

                let code_language = block_language(settings.script_language);
                let open = if !vpl_available || vpl_state.is_visible {
                    None
                } else {
                    editor
                        .buffers
                        .get(idx)
                        .map(|code| vpl_open(vpl_switch.inspect(code, code_language)))
                };
                let blocked_reason = match &open {
                    Some(VplOpen::Blocked(reason)) => Some(reason),
                    _ => None,
                };

                let vpl_button_text = tr(
                    &localization,
                    if vpl_state.is_visible {
                        "stage-ui-vpl-close"
                    } else {
                        "stage-ui-vpl-open"
                    },
                );
                let mut vpl_button = ui.add_enabled(
                    vpl_available && blocked_reason.is_none(),
                    egui::Button::new(vpl_button_text),
                );
                if !vpl_available {
                    vpl_button = vpl_button
                        .on_disabled_hover_text(tr(&localization, "stage-ui-vpl-keystone-only"));
                } else if let Some(reason) = blocked_reason {
                    vpl_button = vpl_button.on_disabled_hover_text(format!(
                        "{}\n{}",
                        tr(&localization, "stage-ui-vpl-unavailable"),
                        reason.show(&VplTexts(&localization))
                    ));
                }
                if vpl_button.clicked() {
                    match open {
                        None => vpl_state.is_visible = false,
                        Some(VplOpen::Open) => vpl_state.is_visible = true,
                        Some(VplOpen::AskAboutComments) => {
                            vpl_switch.confirm_for_stone = Some(idx);
                        }
                        Some(VplOpen::Blocked(_)) => {}
                    }
                }

                let mut remaining_height = ui.available_height();
                if !remaining_height.is_finite() {
                    remaining_height = available_size.y;
                }
                let text_height = editor_height(
                    remaining_height,
                    help_height,
                    ui.spacing().item_spacing.y,
                );

                let font_offset = editor.font_offset;
                if vpl_state.is_visible
                    && let Some(buffer) = editor.buffers.get_mut(idx)
                {
                    let allowed_commands = stone_query
                        .iter()
                        .find(|(_, _, _, index)| index.0 == idx)
                        .and_then(|(_, _, stone_type, _)| {
                            stone_capabilities.get_capabilities(*stone_type)
                        });
                    vpl_code_changed = show_vpl_in_panel(
                        ui,
                        &mut vpl_state,
                        idx,
                        buffer,
                        BlocksSetup {
                            allowed_commands,
                            language: code_language,
                            texts: &VplTexts(&localization),
                        },
                        egui::Vec2::new(available_size.x, text_height),
                        font_offset,
                        editing_locked,
                    );
                }

                if !vpl_state.is_visible
                    && let Some(buffer) = editor.buffers.get_mut(idx)
                {
                    text_before_edit = Some(buffer.clone());
                    egui::ScrollArea::vertical()
                        .max_height(text_height)
                        .show(ui, |ui| {
                            text_edit_response = Some(
                                ui.add_sized(
                                    egui::Vec2::new(available_size.x, text_height),
                                    egui::TextEdit::multiline(buffer)
                                        .code_editor()
                                        .font(FontSelection::FontId(FontId::new(
                                            font_size, Monospace,
                                        )))
                                        .interactive(!editing_locked)
                                        .desired_width(f32::INFINITY),
                                ),
                            );
                        });
                }

                let text_edited = text_edit_response.is_some_and(|r| r.changed());
                if !clearing && (text_edited || vpl_code_changed) {
                    if text_edited && let Some(before) = &text_before_edit {
                        tidy_typed_code(before, &mut editor.buffers[idx], settings.script_language);
                    }

                    info!("Script editor buffer changed");
                    editor.controls_enabled = false;
                    editor.stage_cleared = false;
                    editor.stage_clear_popup_open = false;

                    let stage_id = progression.current_stage_id();

                    let current_codes =
                        stage_scripts.stage_codes(settings.script_language, &stage_id);

                    if current_codes
                        .map(|codes| codes != editor.buffers.as_slice())
                        .unwrap_or(true)
                    {
                        stage_scripts.set_stage_codes(
                            settings.script_language,
                            stage_id,
                            editor.buffers.clone(),
                        );
                    }
                }

                if help_is_open || help_height > 1.0 {
                    let mut remaining = ui.available_size();
                    if !remaining.x.is_finite() {
                        remaining.x = ui.max_rect().width();
                    }
                    // Reserve animated height so the help rises from the bottom.
                    remaining.y = help_height;

                    if let Some(help) = editor.command_help.as_ref() {
                        let font_id = FontId::new(
                            scaled_panel_font_size(10.0, editor.font_offset),
                            Proportional,
                        );

                        ui.allocate_ui_with_layout(
                            egui::Vec2::new(remaining.x, remaining.y),
                            Layout::bottom_up(egui::Align::LEFT),
                            |ui| {
                                ui.add_space(8.0);
                                let content_height = (remaining.y - 8.0).max(0.0);

                                egui::Frame::group(ui.style())
                                    .fill(egui::Color32::from_black_alpha(200))
                                    .stroke(egui::Stroke::new(
                                        1.0_f32,
                                        egui::Color32::from_gray(80),
                                    ))
                                    .inner_margin(egui::Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.set_min_height(content_height);
                                        ui.set_max_height(content_height);

                                        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(
                                            ui,
                                            |ui| {
                                                let command_help_args =
                                                    command_help_args(settings.script_language);
                                                ui.vertical(|ui| {
                                                    let title = tr(&localization, help.title_key);
                                                    ui.label(
                                                        RichText::new(title)
                                                            .strong()
                                                            .font(font_id.clone()),
                                                    );
                                                    ui.add_space(6.0);
                                                    let entry = tr_with_args(
                                                        &localization,
                                                        &help.entry,
                                                        command_help_args,
                                                    )
                                                    .replace("<<dot>>", "."); // https://github.com/kgv/fluent_content/issues/3

                                                    info!(
                                                        "entry: {}, command_help: {:?}",
                                                        entry, command_help_args
                                                    );
                                                    let entry_job = highlight_backtick_segments(
                                                        &entry, &font_id, ui,
                                                    );
                                                ui.label(entry_job);
                                                let selected_stone_type = stone_query
                                                    .iter()
                                                    .find(|(_, _, _, index)| index.0 == editor.selected_idx)
                                                    .map(|(_, _, stone_type, _)| *stone_type);
                                                if matches!(selected_stone_type, Some(StoneType::Type4 | StoneType::Type5)) {
                                                    ui.add_space(4.0);
                                                    let place_syntax = match settings.script_language {
                                                        Language::Rhai => "place(\"right\");",
                                                        Language::Keystone => "place right",
                                                    };
                                                    ui.label(RichText::new(tr_with_args(
                                                        &localization,
                                                        "stage-ui-place-help",
                                                        &[("place", place_syntax)],
                                                    )).font(font_id.clone()));
                                                }
                                                if selected_stone_type == Some(StoneType::Type5) {
                                                    ui.add_space(4.0);
                                                    let (send_syntax, receive_syntax) = match settings.script_language {
                                                        Language::Rhai => ("send(\"go\");", "receive(\"go\");"),
                                                        Language::Keystone => ("send \"go\"", "receive \"go\""),
                                                    };
                                                    ui.label(RichText::new(tr_with_args(
                                                        &localization,
                                                        "stage-ui-signal-help",
                                                        &[("send", send_syntax), ("receive", receive_syntax)],
                                                    )).font(font_id.clone()));
                                                }
                                                ui.add_space(4.0);
                                                });
                                            },
                                        );
                                    });
                            },
                        );
                    } else {
                        // Keep layout space during the closing animation.
                        ui.allocate_space(egui::Vec2::new(remaining.x, remaining.y));
                    }
                }
            });
                    })
                })
        });
    let left = left.response.rect.width().clamp(min_width, max_width);

    if editor.stage_clear_popup_open
        && let Some(action) = completion_window(ctx, &localization)
    {
        play_ui_click(&mut commands, &audio, &settings);
        match action {
            CompletionAction::SelectStage => editor.return_to_stage_select(&mut next_state),
            CompletionAction::Replay => {
                editor.stage_clear_popup_open = false;
                if let Some(stage) = progression.current_stage().cloned() {
                    progression.select_stage(&stage);
                }
            }
        }
    }

    if let Some(stone_idx) = vpl_switch.confirm_for_stone {
        let mut answered = false;
        let mut dialog_open = true;
        egui::Window::new(tr(&localization, "stage-ui-vpl-comments-title"))
            .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .resizable(false)
            .collapsible(false)
            .open(&mut dialog_open)
            .show(ctx, |ui| {
                ui.label(tr(&localization, "stage-ui-vpl-comments-body"));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let switch = tr(&localization, "stage-ui-vpl-comments-switch");
                    if ui.button(switch.as_str()).clicked() {
                        play_ui_click(&mut commands, &audio, &settings);
                        vpl_state.is_visible = editor.selected_idx == stone_idx;
                        answered = true;
                    }
                    let cancel = tr(&localization, "stage-ui-vpl-comments-cancel");
                    if ui.button(cancel.as_str()).clicked() {
                        play_ui_click(&mut commands, &audio, &settings);
                        answered = true;
                    }
                });
            });
        if answered || !dialog_open {
            vpl_switch.confirm_for_stone = None;
        }
    }

    // Display stage name in top-right corner
    let stage_name = progression
        .current_stage()
        .map(|stage| localized_stage_name(&localization, stage))
        .unwrap_or_default();

    let top_right_margin = 12.0;
    let label_color = egui::Color32::from_white_alpha(200);
    let font_id = FontId::new(scaled_panel_font_size(10.0, 0.0), Proportional);

    egui::Area::new(Id::new("stage_name_overlay"))
        .anchor(
            Align2::RIGHT_TOP,
            egui::Vec2::new(-top_right_margin, top_right_margin),
        )
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.label(RichText::new(stage_name).font(font_id).color(label_color));
        });

    if (letterbox_offsets.left - left).abs() > f32::EPSILON {
        info!(
            "Updating letterbox offsets: left={} (was {})",
            left, letterbox_offsets.left
        );
        letterbox_offsets.left = left;
    }
}

fn set_stage_text_styles(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.text_styles = [
        (
            TextStyle::Heading,
            FontId::new(scaled_panel_font_size(16.0, 0.0), Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(scaled_panel_font_size(10.0, 0.0), Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(scaled_panel_font_size(10.0, 0.0), Monospace),
        ),
        (
            TextStyle::Button,
            FontId::new(scaled_panel_font_size(10.0, 0.0), Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(scaled_panel_font_size(8.0, 0.0), Proportional),
        ),
    ]
    .into();
    ctx.set_global_style(style);
}

enum CompletionAction {
    SelectStage,
    Replay,
}

fn completion_window(ctx: &egui::Context, localization: &Localization) -> Option<CompletionAction> {
    let mut open = true;
    let mut action = None;
    let title = tr(localization, "stage-ui-complete-window-title");
    let body = tr(localization, "stage-ui-complete-body");
    let style = ctx.global_style();
    let width = ctx.fonts_mut(|fonts| {
        let close = fonts.row_height(&TextStyle::Heading.resolve(&style));
        let mut measure = |text: &str, kind: TextStyle| {
            fonts
                .layout_no_wrap(text.to_owned(), kind.resolve(&style), egui::Color32::WHITE)
                .size()
                .x
        };
        // egui centers the title between two spacers, then reserves a square
        // one heading row high for the close button (three gaps in total).
        let title_width =
            measure(&title, TextStyle::Heading) + close + 3.0 * style.spacing.item_spacing.x;
        title_width.max(measure(&body, TextStyle::Body))
    });
    let outer_width = (width + egui::Frame::window(&style).total_margin().sum().x).ceil();
    egui::Window::new(title)
        .min_width(outer_width)
        .anchor(Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .order(egui::Order::Foreground)
        .resizable(false)
        .collapsible(false)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.heading(tr(localization, "stage-ui-complete-heading"));
            ui.add_space(8.0);
            ui.label(body);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui
                    .button(tr(localization, "stage-ui-complete-select"))
                    .clicked()
                {
                    action = Some(CompletionAction::SelectStage);
                }
                if ui
                    .button(tr(localization, "stage-ui-complete-replay"))
                    .clicked()
                {
                    action = Some(CompletionAction::Replay);
                }
            });
        });

    // Dismissing the window also leaves a fresh stage ready for the next run.
    if !open
        || ctx
            .input(|input| input.key_pressed(egui::Key::Escape) || input.key_pressed(egui::Key::F3))
    {
        action.get_or_insert(CompletionAction::Replay);
    }
    action
}

/// Each frame, pull at most one next command from the active program and append it to the Stone.
pub fn tick_script_program(
    mut editor: ResMut<ScriptEditorState>,
    localization: Res<Localization>,
    mut append_writer: MessageWriter<StoneAppendCommandMessage>,
    players: Query<(Entity, &CollidingEntities), With<Player>>,
    stone_query: Query<(Entity, &GlobalTransform, &StoneIndex, &StoneType), With<StoneRune>>,
    stone_states: Query<&StoneCommandState, With<StoneRune>>,
    tiles: Query<(), With<StageTile>>,
    stones: Query<(), With<StoneRune>>,
    spatial: SpatialQuery,
) {
    if !editor.controls_enabled {
        editor.active_programs.clear();
        return;
    }

    let mut runtime_error = None;
    let mut pending_commands = Vec::new();

    for (stone_entity, stone_transform, stone_index, _) in stone_query.iter() {
        let idx = stone_index.0;

        let Some(Some(program)) = editor.active_programs.get_mut(idx) else {
            continue;
        };

        if let Ok(stone_state) = stone_states.get(stone_entity)
            && (stone_state.is_busy() || !stone_state.queue.is_empty())
        {
            continue;
        }

        let player_touched = is_player_touching_stone(&players, stone_entity);

        let mut state = ScriptState::default();
        state.insert(
            PLAYER_TOUCHED_STATE_KEY.to_string(),
            ScriptStateValue::Bool(player_touched),
        );
        state.insert(
            RAND_STATE_KEY.to_string(),
            ScriptStateValue::Float(rand::rng().random_range(0.0..1.0)),
        );

        let directions = [
            ("up", Vec2::Y),
            ("down", Vec2::NEG_Y),
            ("left", Vec2::NEG_X),
            ("right", Vec2::X),
        ];
        let stone_scale = stone_transform.scale().x;

        let step_size = stone_states
            .get(stone_entity)
            .map(|s| s.step_size)
            .unwrap_or(super::stone::STONE_STEP_DISTANCE);

        let collider_radius = super::stone::STONE_COLLIDER_RADIUS * stone_scale;
        let check_dist = step_size * stone_scale;
        let origin = stone_transform.translation().truncate();

        let player_entities: Vec<Entity> = players.iter().map(|(e, _)| e).collect();
        let mut excluded_entities = vec![stone_entity];
        excluded_entities.extend(player_entities);
        let filter =
            SpatialQueryFilter::from_mask(LayerMask::ALL).with_excluded_entities(excluded_entities);

        let cast_shape = Collider::circle(collider_radius);
        let cast_config = ShapeCastConfig::from_max_distance(check_dist);

        for (name, dir) in directions {
            let ray_dir = Dir2::new(dir).expect("Invalid direction");
            let hit = spatial.cast_shape(&cast_shape, origin, 0.0, ray_dir, &cast_config, &filter);
            let is_blocked =
                hit.is_some_and(|h| tiles.get(h.entity).is_ok() || stones.get(h.entity).is_ok());
            state.insert(
                format!("is-empty-{}", name),
                ScriptStateValue::Bool(!is_blocked),
            );
        }

        if let Some(command) = program.next(&state) {
            pending_commands.push(StoneAppendCommandMessage {
                stone_index: idx,
                command: command.clone(),
                external_action_id: None,
                external_generation: None,
            });
        } else if let Some(error) = program.take_error() {
            runtime_error = Some(error);
            break;
        }
    }

    if let Some(error) = runtime_error {
        editor.last_run_feedback = Some(script_error_message(&localization, &error));
        editor.controls_enabled = false;
        editor.active_programs.clear();
        editor.pending_player_reset = true;
        return;
    }

    append_writer.write_batch(pending_commands);
}

fn is_player_touching_stone(
    players: &Query<(Entity, &CollidingEntities), With<Player>>,
    stone_entity: Entity,
) -> bool {
    let Some((_, player_collisions)) = players.iter().next() else {
        return false;
    };

    player_collisions
        .iter()
        .any(|&entity| entity == stone_entity)
}

pub fn tutorial_dialog_for_stage(stage_id: &StageId) -> Option<TutorialDialog> {
    let id = &stage_id.0;
    Some(TutorialDialog::new(format!("stage-{}-text", id)))
}

fn command_help_for_stage(stage_id: &StageId) -> Option<CommandHelpDialog> {
    Some(CommandHelpDialog::new(
        "stage-ui-command-help-title",
        format!("stage-{}-description", stage_id.0),
    ))
}

fn command_help_args(language: Language) -> &'static [(&'static str, &'static str)] {
    match language {
        Language::Rhai => &[
            ("move-up", "move(\"up\");"),
            ("move-down", "move(\"down\");"),
            ("move-right", "move(\"right\");"),
            ("move-left", "move(\"left\");"),
            ("sleep", "sleep(<seconds>);"),
            ("sleep-1", "sleep(1);"),
            ("sleep-2x5", "sleep(2<<dot>>5);"), // https://github.com/kgv/fluent_content/issues/3
            ("is-touched", "is_touched();"),
            ("is-empty-down", "is_empty(\"down\")"),
            ("dig-up", "dig(\"up\");"),
            ("dig-down", "dig(\"down\");"),
            ("dig-left", "dig(\"left\");"),
            ("dig-right", "dig(\"right\");"),
            ("place-right", "place(\"right\");"),
            ("loop-example", "loop {\n    move(\"up\");\n}"),
            (
                "loop-example2",
                "loop {\n    move(\"up\");\n    sleep(1);\n}",
            ),
            (
                "is-touched-example",
                "loop {\n    if is_touched() {\n        <<dot>><<dot>><<dot>>\n    }\n}",
            ),
            (
                "is-empty-example",
                "loop {\n    if is_empty(\"down\") {\n        move(\"down\");\n    } else {\n        dig(\"down\");\n    }\n}",
            ),
        ],
        Language::Keystone => &[
            ("move-up", "move up"),
            ("move-down", "move down"),
            ("move-right", "move right"),
            ("move-left", "move left"),
            ("sleep-1", "sleep 1<<dot>>0"),
            ("sleep-2x5", "sleep 2<<dot>>5"),
            ("place-right", "place right"),
        ],
    }
}

fn highlight_backtick_segments(text: &str, font_id: &FontId, ui: &egui::Ui) -> LayoutJob {
    let mut job = LayoutJob::default();
    let normal_format = TextFormat {
        font_id: font_id.clone(),
        color: ui.visuals().strong_text_color(),
        ..Default::default()
    };
    let highlight_format = TextFormat {
        font_id: FontId::new(font_id.size, egui::FontFamily::Monospace),
        color: egui::Color32::from_rgb(240, 220, 140),
        ..Default::default()
    };

    let mut in_highlight = false;
    for segment in text.split('`') {
        let format = if in_highlight {
            highlight_format.clone()
        } else {
            normal_format.clone()
        };
        job.append(segment, 0.0, format);
        in_highlight = !in_highlight;
    }

    job
}

fn chunk_tutorial_text(input: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = Vec::new();

    for line in input.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                chunks.push(current.join("\n"));
                current.clear();
            }
        } else if line == "____" {
            current.push("".to_string());
        } else {
            current.push(line.trim().to_string());
        }
    }

    if !current.is_empty() {
        chunks.push(current.join("\n"));
    }

    chunks
}

fn update_overlay_text(panel: &TutorialOverlayPanel, text: &mut Text) {
    text.0.clear();
    text.0.push_str(panel.current_text());
    if panel.has_next() {
        text.0.push_str("\n\n");
    }
}

fn hide_tutorial_overlays(
    commands: &mut Commands,
    overlays: &Query<Entity, With<StageTutorialOverlay>>,
) {
    for entity in overlays.iter() {
        commands.entity(entity).try_despawn();
    }
}

fn tutorial_font(asset_store: &AssetStore, localization: &Localization) -> Option<Handle<Font>> {
    if localization.locales().next() == Some(&unic_langid::langid!("zh-Hans")) {
        if let Some(font) = asset_store.font(FontKey::Chinese) {
            return Some(font);
        }
        warn!("Tutorial: Chinese font is missing, falling back to default");
    }
    asset_store.font(FontKey::Default)
}

pub fn spawn_tutorial_overlay(
    commands: &mut Commands,
    asset_store: &AssetStore,
    localization: &Localization,
    dialog: &TutorialDialog,
    letterbox_offsets: &LetterboxOffsets,
) {
    let Some(font) = tutorial_font(asset_store, localization) else {
        warn!("Tutorial overlay: default font is missing");
        return;
    };

    let body = tr_or(localization, &dialog.body_key, "");
    let chunks = chunk_tutorial_text(&body);
    let mut body_value = if chunks.is_empty() {
        String::new()
    } else {
        chunks[0].clone()
    };
    if chunks.len() > 1 {
        body_value.push_str("\n\n");
    }

    let mut body_entity = None;
    let overlay_entity = commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                position_type: PositionType::Absolute,
                padding: UiRect {
                    left: Val::Px(letterbox_offsets.left),
                    right: Val::Px(letterbox_offsets.right),
                    top: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                },
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            ZIndex(5),
            StageTutorialOverlay,
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        width: Val::Px(460.0),
                        padding: UiRect {
                            left: Val::Px(18.0),
                            right: Val::Px(18.0),
                            top: Val::Px(16.0),
                            bottom: Val::Px(18.0),
                        },
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::FlexEnd,
                        row_gap: Val::Px(8.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.04, 0.04, 0.75)),
                ))
                .with_children(|panel| {
                    let entity = panel
                        .spawn((
                            Node {
                                width: Val::Percent(100.0),
                                ..default()
                            },
                            Text::new(body_value),
                            TextFont {
                                font: FontSource::Handle(font.clone()),
                                font_size: FontSize::Px(20.0),
                                ..default()
                            },
                            TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                            TextColor(Color::srgb(0.95, 0.95, 0.95)),
                        ))
                        .id();
                    body_entity = Some(entity);

                    if chunks.len() > 1 {
                        panel.spawn((
                            StageTutorialHint,
                            Node {
                                width: Val::Percent(100.0),
                                ..default()
                            },
                            Text::new(tr(localization, "stage-ui-tutorial-next-hint")),
                            TextFont {
                                font: FontSource::Handle(font.clone()),
                                font_size: FontSize::Px(20.0),
                                ..default()
                            },
                            TextLayout::new(Justify::Right, LineBreak::WordBoundary),
                            TextColor(Color::srgb(0.95, 0.95, 0.95)),
                        ));
                    }
                });
        })
        .id();

    if let Some(body_entity) = body_entity {
        commands
            .entity(overlay_entity)
            .insert(TutorialOverlayPanel {
                chunks,
                current_chunk: 0,
                body_entity,
            });
    }
}

pub fn spawn_tutorial_start_hint(
    commands: &mut Commands,
    asset_store: &AssetStore,
    localization: &Localization,
    letterbox_offsets: &LetterboxOffsets,
) {
    let Some(font) = tutorial_font(asset_store, localization) else {
        warn!("Tutorial start hint: default font is missing");
        return;
    };

    let hint_text = tr(localization, "stage-ui-tutorial-start-hint");

    let overlay_entity = commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                position_type: PositionType::Absolute,
                padding: UiRect {
                    left: Val::Px(letterbox_offsets.left + 20.0),
                    right: Val::Px(letterbox_offsets.right + 20.0),
                    top: Val::Px(0.0),
                    bottom: Val::Px(30.0),
                },
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::FlexEnd,
                ..default()
            },
            ZIndex(5),
            StageTutorialOverlay,
        ))
        .with_children(|parent| {
            parent
                .spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.04, 0.04, 0.75)),
                ))
                .with_children(|panel| {
                    panel.spawn((
                        Node { ..default() },
                        Text::new(hint_text),
                        TextFont {
                            font: FontSource::Handle(font.clone()),
                            font_size: FontSize::Px(18.0),
                            ..default()
                        },
                        TextColor(Color::srgb(0.95, 0.95, 0.95)),
                    ));
                });
        })
        .id();
    commands
        .entity(overlay_entity)
        .insert(TutorialOverlayPanel {
            chunks: Vec::new(),
            current_chunk: 0,
            body_entity: Entity::PLACEHOLDER,
        });
}

pub fn handle_tutorial_overlay_input(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut tutorial_overlays: Query<(&StageTutorialOverlay, &mut Node)>,
    mut tutorial_overlay_panels: Query<
        (Entity, &mut TutorialOverlayPanel),
        With<StageTutorialOverlay>,
    >,
    mut tutorial_hints: Query<(Entity, &mut StageTutorialHint)>,
    mut texts: Query<&mut Text>,
    letterbox_offsets: ResMut<LetterboxOffsets>,
) {
    if letterbox_offsets.is_changed()
        && let Some((_, mut overlay)) = tutorial_overlays.iter_mut().next()
    {
        overlay.padding.left = Val::Px(letterbox_offsets.left);
    }

    if !keys.just_pressed(KeyCode::Enter) {
        return;
    }

    if let Some((entity, mut overlay)) = tutorial_overlay_panels.iter_mut().next() {
        if overlay.advance() {
            if let Ok(mut text) = texts.get_mut(overlay.body_entity) {
                update_overlay_text(&overlay, &mut text);
            }
            if overlay.next_is_last() {
                tutorial_hints
                    .iter_mut()
                    .for_each(|(entity, mut _hint_text)| {
                        commands.entity(entity).try_despawn();
                    });
            }
        } else {
            commands.entity(entity).try_despawn();
        }
    }
}

#[cfg(test)]
mod tutorial_tests;

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use fluent::{FluentArgs, FluentBundle, FluentResource};
    use unic_langid::LanguageIdentifier;

    use super::{
        Language, MIN_EDITOR_HEIGHT, ScriptEditorState, VplOpen, VplSwitchState, block_language,
        blocks_available, command_help_args, editor_height, vpl_open,
    };
    use crate::{
        resources::{script_engine::KeystoneScriptExecutor, stage_catalog::StageCatalog},
        util::script_types::ScriptStepper,
    };

    fn locale_ftl(locale: &str, file: &str) -> String {
        let path = format!(
            "{}/assets/locales/{locale}/{file}",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"))
    }

    fn stage_variables(source: &str, key: &str) -> BTreeSet<String> {
        let prefix = format!("{key} =");
        let mut lines = source.lines();
        let first = lines
            .find_map(|line| line.strip_prefix(prefix.as_str()))
            .unwrap_or_else(|| panic!("stages.ftl has no {key}"));
        // Stage text uses direct variable placeables, for example `{$move-up}`.
        std::iter::once(first)
            .chain(lines.take_while(|line| line.starts_with(' ') || line.is_empty()))
            .flat_map(|line| line.split('{').skip(1))
            .filter_map(|placeable| placeable.trim_start().strip_prefix('$'))
            .map(|reference| {
                reference
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
                    .next()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn published_stage_texts_and_help_format_in_all_locales() {
        let catalog = StageCatalog::load_from_assets();
        let mut args = FluentArgs::new();
        for &(name, value) in command_help_args(Language::Rhai) {
            args.set(name, value);
        }
        let mut japanese_help_variables = BTreeMap::new();

        for locale in ["ja-JP", "en-US", "zh-Hans"] {
            let stages = locale_ftl(locale, "stages.ftl");
            let id: LanguageIdentifier = locale.parse().unwrap();
            let mut bundle = FluentBundle::new(vec![id]);
            for (file, source) in [
                ("main.ftl", locale_ftl(locale, "main.ftl")),
                ("stages.ftl", stages.clone()),
            ] {
                let resource = FluentResource::try_new(source)
                    .unwrap_or_else(|(_, errors)| panic!("{locale} {file}: {errors:?}"));
                bundle
                    .add_resource(resource)
                    .unwrap_or_else(|errors| panic!("{locale} {file}: {errors:?}"));
            }

            for stage in catalog.iter().filter(|stage| stage.published) {
                for (suffix, format_args) in [("text", None), ("description", Some(&args))] {
                    let key = format!("stage-{}-{suffix}", stage.id);
                    let pattern = bundle
                        .get_message(&key)
                        .and_then(|message| message.value())
                        .unwrap_or_else(|| panic!("{locale} has no value for {key}"));
                    let mut errors = Vec::new();
                    let text = bundle.format_pattern(pattern, format_args, &mut errors);
                    assert!(errors.is_empty(), "{locale} {key}: {errors:?}");

                    let variables = stage_variables(&stages, &key);
                    if suffix == "text" {
                        assert!(variables.is_empty(), "{locale} {key}: {variables:?}");
                    } else {
                        assert!(
                            text.chars().any(char::is_alphanumeric),
                            "{locale} {key} is a placeholder: {text:?}"
                        );
                        if locale == "ja-JP" {
                            japanese_help_variables.insert(key.clone(), variables);
                        } else {
                            assert_eq!(variables, japanese_help_variables[&key], "{locale} {key}");
                        }
                    }

                    for line in text.lines().map(str::trim) {
                        if !line.is_empty() && line.bytes().all(|byte| byte == b'_') {
                            assert_eq!(line, "____", "{locale} {key}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn completion_window_fits_from_first_visible_frame_in_every_locale() {
        use super::{AssetStore, FontKey, completion_window, egui, set_stage_text_styles, tr};
        use crate::{
            scenes::assets::DEFAULT_GROUP,
            util::{
                font::apply_font_for_locale, localization::stage_title_tests::load_localizations,
            },
        };
        use bevy::prelude::{Assets, Font};
        let mut store = AssetStore::default();
        let mut fonts = Assets::default();
        for &(key, path) in DEFAULT_GROUP.fonts {
            if key == FontKey::Default as u32 || key == FontKey::Chinese as u32 {
                let bytes =
                    std::fs::read(format!("{}/assets/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
                store.insert_font(key, fonts.add(Font::from_bytes(bytes)));
            }
        }
        for localization in load_localizations() {
            let locale = localization.locales().next().unwrap().to_string();
            let title = tr(&localization, "stage-ui-complete-window-title");
            for (w, h, dpi) in [
                (1097., 686., 1.75),
                (960., 540., 1.),
                (1280., 720., 1.),
                (1920., 1080., 1.),
            ] {
                let ctx = egui::Context::default();
                apply_font_for_locale(&ctx, &locale, &store, &fonts);
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
                let mut first_width = None;
                let mut visible = 0;
                for frame in 0..8 {
                    let mut input = egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(frame as f64 / 30.0),
                        ..Default::default()
                    };
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(dpi);
                    let output = ctx.run_ui(input, |_| {
                        set_stage_text_styles(&ctx);
                        completion_window(&ctx, &localization);
                    });
                    let texts: Vec<_> = output
                        .shapes
                        .iter()
                        .filter_map(|shape| match &shape.shape {
                            egui::Shape::Text(text) => Some(text),
                            _ => None,
                        })
                        .collect();
                    if !texts.is_empty() {
                        visible += 1;
                        let rect = ctx
                            .memory(|m| m.area_rect(egui::Id::new(Some(title.as_str()))))
                            .unwrap();
                        let label = format!("{locale} {w}x{h} frame {frame} {rect:?}");
                        assert!(texts.iter().any(|t| t.galley.text() == title), "{label}");
                        assert!(screen.contains_rect(rect), "{label}");
                        assert!(rect.center().distance(screen.center()) <= 1.0, "{label}");
                        assert!(
                            (rect.width() - *first_width.get_or_insert(rect.width())).abs() <= 1.0,
                            "{label}"
                        );
                        assert_eq!(texts.len(), 5, "{label}");
                        for text in texts {
                            assert!(
                                rect.expand(1.0).contains_rect(text.visual_bounding_rect()),
                                "{label} {:?}",
                                text.galley.text()
                            );
                            assert!(
                                !text.galley.elided && text.galley.rows.len() == 1,
                                "{label} {:?}",
                                text.galley.text()
                            );
                        }
                    }
                    output.drop_without_applying_deltas();
                }
                assert!(visible >= 5, "{locale} {w}x{h}");
            }
        }
    }

    #[test]
    fn keystone_command_help_examples_compile() {
        let executor = KeystoneScriptExecutor::default();

        for (key, example) in command_help_args(Language::Keystone) {
            let source = example.replace("<<dot>>", ".");
            if let Err(error) = executor.compile_step(&source, None) {
                panic!("Keystone help example {key} ({source:?}) failed to compile: {error:?}");
            }
        }
    }

    #[test]
    fn vpl_opens_only_for_code_the_blocks_can_show() {
        let open = |code: &str, language| {
            vpl_open(VplSwitchState::default().inspect(code, block_language(language)))
        };

        assert_eq!(open("move up", Language::Keystone), VplOpen::Open);
        assert_eq!(open("move(\"up\");", Language::Rhai), VplOpen::Open);
        assert_eq!(
            open("// go\nmove(\"up\");", Language::Rhai),
            VplOpen::AskAboutComments
        );
        assert!(matches!(
            open("fn go() { move(\"up\"); }", Language::Rhai),
            VplOpen::Blocked(_)
        ));
        assert!(matches!(
            open("loop 3\n    move up", Language::Keystone),
            VplOpen::Blocked(_)
        ));
        assert!(matches!(
            open("move up", Language::Rhai),
            VplOpen::Blocked(_)
        ));
    }

    #[test]
    fn the_editor_fills_what_is_left_below_its_rows() {
        assert_eq!(editor_height(500.0, 0.0, 4.0), 500.0);
        assert_eq!(editor_height(500.0, 220.0, 4.0), 276.0);
        assert_eq!(editor_height(100.0, 0.0, 4.0), MIN_EDITOR_HEIGHT);
    }

    #[test]
    fn rhai_blocks_are_offered_only_in_experimental_builds() {
        assert!(blocks_available(Language::Keystone));
        assert_eq!(
            blocks_available(Language::Rhai),
            cfg!(feature = "experimental")
        );
    }

    #[test]
    fn vpl_inspection_is_redone_when_the_code_or_language_changes() {
        let mut switch = VplSwitchState::default();
        let rhai = block_language(Language::Rhai);
        let keystone = block_language(Language::Keystone);

        assert_eq!(vpl_open(switch.inspect("move up", keystone)), VplOpen::Open);
        assert!(matches!(
            vpl_open(switch.inspect("move up", rhai)),
            VplOpen::Blocked(_)
        ));
        assert_eq!(
            vpl_open(switch.inspect("move(\"up\");", rhai)),
            VplOpen::Open
        );
    }

    #[test]
    fn resize_buffers_preserves_saved_codes_and_normalizes_selection() {
        let mut editor = ScriptEditorState {
            selected_idx: 2,
            ..Default::default()
        };
        let saved = ["first".to_string()];

        editor.resize_buffers(3, Some(&saved));

        assert_eq!(editor.buffers, ["first", "", ""]);
        assert_eq!(editor.selected_idx, 2);

        editor.resize_buffers(1, Some(&saved));

        assert_eq!(editor.buffers, ["first"]);
        assert_eq!(editor.selected_idx, 0);
    }

    #[test]
    fn normalize_selected_idx_handles_empty_buffers() {
        let mut editor = ScriptEditorState {
            selected_idx: 4,
            ..Default::default()
        };

        editor.normalize_selected_idx();

        assert_eq!(editor.selected_idx, 0);
    }
}
