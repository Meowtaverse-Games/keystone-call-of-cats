use super::*;
use crate::{
    resources::stage_catalog::StageCatalog, scenes::assets::DEFAULT_GROUP,
    util::localization::stage_title_tests::load_localizations,
};
use bevy::{
    camera::RenderTargetInfo,
    ecs::system::RunSystemOnce,
    input::InputPlugin,
    picking::DefaultPickingPlugins,
    text::{TextLayoutInfo, TextPlugin},
    ui::UiPlugin,
    window::{WindowPlugin, WindowResolution},
};
use egui::{FontFamily::Proportional, epaint::text::FontsImpl};

fn tutorial_fonts(fonts: &mut Assets<Font>, include_chinese: bool) -> AssetStore {
    let mut store = AssetStore::default();
    for &(key, path) in DEFAULT_GROUP.fonts {
        if key == FontKey::Default as u32 || (include_chinese && key == FontKey::Chinese as u32) {
            let bytes =
                std::fs::read(format!("{}/assets/{path}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            store.insert_font(key, fonts.add(Font::from_bytes(bytes)));
        }
    }
    store
}

#[test]
fn tutorial_fonts_match_locale_and_fall_back_to_default() {
    let mut fonts = Assets::default();
    let store = tutorial_fonts(&mut fonts, true);
    let fallback = tutorial_fonts(&mut fonts, false);
    for localization in load_localizations() {
        let locale = localization.locales().next().unwrap().to_string();
        let expected = match locale.as_str() {
            "zh-Hans" => FontKey::Chinese,
            "ja-JP" | "en-US" => FontKey::Default,
            _ => panic!("unexpected locale {locale}"),
        };
        for (store, key) in [
            (&fallback, Some(FontKey::Default)),
            (&store, Some(expected)),
            (&AssetStore::default(), None),
        ] {
            let mut world = World::new();
            let offsets = LetterboxOffsets::default();
            let dialog = tutorial_dialog_for_stage(&StageId::from("move-01")).unwrap();
            spawn_tutorial_start_hint(&mut world.commands(), store, &localization, &offsets);
            spawn_tutorial_overlay(
                &mut world.commands(),
                store,
                &localization,
                &dialog,
                &offsets,
            );
            world.flush();

            let Some(key) = key else {
                assert_eq!(
                    world.query::<&StageTutorialOverlay>().iter(&world).count(),
                    0
                );
                continue;
            };
            let mut texts = world.query::<(&Text, &TextFont)>();
            assert_eq!(texts.iter(&world).count(), 3, "{locale}");
            for (text, font) in texts.iter(&world) {
                assert_eq!(
                    font.font,
                    FontSource::Handle(store.font(key).unwrap()),
                    "{locale}: {text:?}"
                );
            }
        }
    }
}

#[test]
fn tutorial_fonts_cover_published_text_and_hints_without_fallback() {
    let catalog = StageCatalog::load_from_assets();
    let mut assets = Assets::default();
    let store = tutorial_fonts(&mut assets, true);
    for localization in load_localizations() {
        let locale = localization.locales().next().unwrap();
        let mut world = World::new();
        spawn_tutorial_start_hint(&mut world.commands(), &store, &localization, &default());
        world.flush();
        let source = &world.query::<&TextFont>().single(&world).unwrap().font;
        let FontSource::Handle(handle) = source else {
            panic!("expected a font handle")
        };
        let font = assets.get(handle).unwrap();

        // Inspect the character map of just the spawned font, without egui's fallback faces.
        let mut defs = egui::FontDefinitions::empty();
        defs.font_data.insert(
            "tutorial".into(),
            egui::FontData::from_owned(font.data.as_ref().to_vec()).into(),
        );
        defs.families.insert(Proportional, vec!["tutorial".into()]);
        let mut fonts = FontsImpl::new(default(), defs);
        let mut face = fonts.font(&Proportional);
        let characters = face.characters();
        let stages: Vec<_> = catalog
            .iter()
            .filter(|s| s.published)
            .map(|s| format!("stage-{}-text", s.id))
            .collect();
        assert!(!stages.is_empty());
        for key in stages.iter().map(String::as_str).chain([
            "stage-ui-tutorial-next-hint",
            "stage-ui-tutorial-start-hint",
        ]) {
            let text = tr_or(&localization, key, "");
            assert!(!text.is_empty(), "{locale} {key}");
            for c in text.chars().filter(|&c| c != '\n' && c != '\r') {
                assert!(characters.contains_key(&c), "{locale} {key}: missing {c:?}");
            }
        }
    }
}

fn tutorial_layout_app() -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        InputPlugin,
        WindowPlugin::default(),
        DefaultPickingPlugins,
        TextPlugin,
        UiPlugin,
    ))
    .init_asset::<Image>()
    .init_asset::<TextureAtlasLayout>()
    .init_resource::<ClearColor>()
    .init_resource::<LetterboxOffsets>();
    let resolution = WindowResolution::new(960, 540).with_scale_factor_override(1.0);
    let world = app.world_mut();
    world
        .query::<&mut Window>()
        .single_mut(world)
        .unwrap()
        .resolution = resolution;
    let camera = world.spawn(Camera2d).id();
    world
        .get_mut::<Camera>(camera)
        .unwrap()
        .computed
        .target_info = Some(RenderTargetInfo {
        physical_size: UVec2::new(960, 540),
        scale_factor: 1.0,
    });
    app.finish();
    app.cleanup();
    app
}

fn bounds(world: &World, entity: Entity) -> Rect {
    let node = world.get::<ComputedNode>(entity).unwrap();
    let transform = world.get::<UiGlobalTransform>(entity).unwrap();
    Rect::from_center_size(transform.translation, node.size())
}

fn assert_tutorial_fits(world: &World, root: Entity, left: f32, context: &str) -> f32 {
    let panel = world.get::<Children>(root).unwrap()[0];
    let frame = bounds(world, panel);
    let available = Rect::new(left, 0., 960., 540.);
    assert!(
        available.contains(frame.min) && available.contains(frame.max),
        "{context}: {frame:?} outside {available:?}"
    );
    if world.get::<TutorialOverlayPanel>(root).unwrap().body_entity != Entity::PLACEHOLDER {
        assert_eq!(frame.width(), 460., "{context}");
    }
    let mut bottom = frame.min.y;
    for child in world.get::<Children>(panel).unwrap().iter() {
        let rect = bounds(world, child);
        let layout = world.get::<TextLayoutInfo>(child).unwrap();
        assert!(
            frame.contains(rect.min) && frame.contains(rect.max) && rect.min.y >= bottom,
            "{context}: {rect:?} outside {frame:?} or overlaps previous text"
        );
        // Bevy's full line width includes trailing spaces. Check the rendered glyphs
        // against the panel, including its padding, and the line height against the node.
        assert!(
            !layout.glyphs.is_empty() && layout.size.y <= rect.height() + 1.,
            "{context}: text {:?} does not fit in {rect:?}",
            layout.size
        );
        for glyph in &layout.glyphs {
            let ink =
                Rect::from_center_size(rect.min + glyph.position, glyph.atlas_info.rect.size());
            assert!(
                frame.contains(ink.min) && frame.contains(ink.max),
                "{context}: glyph {ink:?} outside {frame:?}"
            );
        }
        bottom = rect.max.y;
    }
    frame.height()
}

#[test]
fn tutorial_layout_fits_minimum_viewport() {
    let mut app = tutorial_layout_app();
    let store = tutorial_fonts(&mut app.world_mut().resource_mut::<Assets<Font>>(), true);
    let catalog = StageCatalog::load_from_assets();
    for localization in load_localizations() {
        let locale = localization.locales().next().unwrap();
        let mut tallest = (0., String::new());
        for left in [120., 240., 480.] {
            let offsets = LetterboxOffsets { left, right: 0. };
            app.insert_resource(offsets);
            spawn_tutorial_start_hint(
                &mut app.world_mut().commands(),
                &store,
                &localization,
                &offsets,
            );
            app.update();
            let world = app.world_mut();
            let root = world
                .query_filtered::<Entity, With<StageTutorialOverlay>>()
                .single(world)
                .unwrap();
            assert_tutorial_fits(world, root, left, &format!("{locale} start"));
            world.despawn(root);

            for stage in catalog.iter().filter(|stage| stage.published) {
                let dialog = tutorial_dialog_for_stage(&stage.id).unwrap();
                spawn_tutorial_overlay(
                    &mut app.world_mut().commands(),
                    &store,
                    &localization,
                    &dialog,
                    &offsets,
                );
                app.update();
                let world = app.world_mut();
                let root = world
                    .query_filtered::<Entity, With<TutorialOverlayPanel>>()
                    .single(world)
                    .unwrap();
                let panel = world.get::<TutorialOverlayPanel>(root).unwrap();
                let pages = panel.chunks.len();
                assert!(pages > 0, "{locale} {}", stage.id);
                let body = panel.body_entity;
                let font = world.get::<TextFont>(body).unwrap().font.clone();
                for page in 1..=pages {
                    let world = app.world_mut();
                    let context = format!("{locale} {} page {page} left {left}", stage.id);
                    let panel = world.get::<TutorialOverlayPanel>(root).unwrap();
                    assert_eq!(panel.current_chunk + 1, page);
                    assert_eq!(world.get::<TextFont>(body).unwrap().font, font);
                    let hints = world
                        .query_filtered::<&Text, With<StageTutorialHint>>()
                        .iter(world)
                        .map(|text| text.0.as_str())
                        .collect::<Vec<_>>();
                    let next_hint = tr(&localization, "stage-ui-tutorial-next-hint");
                    let expected = (page < pages).then_some(next_hint.as_str());
                    assert_eq!(hints, expected.as_slice(), "{context}");
                    let height = assert_tutorial_fits(world, root, left, &context);
                    if height > tallest.0 {
                        tallest = (height, context);
                    }
                    world
                        .resource_mut::<ButtonInput<KeyCode>>()
                        .press(KeyCode::Enter);
                    world
                        .run_system_once(handle_tutorial_overlay_input)
                        .unwrap();
                    world
                        .resource_mut::<ButtonInput<KeyCode>>()
                        .reset(KeyCode::Enter);
                    app.update();
                }
                assert!(app.world().get::<StageTutorialOverlay>(root).is_none());
            }
        }
        println!("{}: tallest panel {} px", tallest.1, tallest.0);
    }
}
