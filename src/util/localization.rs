use bevy_fluent::prelude::Localization;
use fluent::FluentArgs;
use fluent_content::{Content, Request};

use crate::{resources::stage_catalog::StageMeta, util::script_types::ScriptExecutionError};

pub fn tr(localization: &Localization, key: &str) -> String {
    localization.content(key).unwrap_or_else(|| key.to_string())
}

pub fn tr_or(localization: &Localization, key: &str, fallback: &str) -> String {
    localization
        .content(key)
        .unwrap_or_else(|| fallback.to_string())
}

pub fn tr_with_args(localization: &Localization, key: &str, args: &[(&str, &str)]) -> String {
    if args.is_empty() {
        return tr(localization, key);
    }

    let mut request = String::from(key);
    request.push('?');
    for (index, (name, value)) in args.iter().enumerate() {
        if index > 0 {
            request.push('&');
        }
        request.push_str(name);
        request.push('=');
        request.push_str(value);
    }

    localization
        .content(request.as_str())
        .unwrap_or_else(|| key.to_string())
}

/// Translates the text of the blocks editor (keystone-blocks) with the `vpl-` keys.
pub struct VplTexts<'a>(pub &'a Localization);

impl keystone_blocks::Texts for VplTexts<'_> {
    fn text(&self, key: &str, args: &[(&str, &str)]) -> Option<String> {
        translate(self.0, key, args)
    }
}

fn translate<C>(content: &C, key: &str, args: &[(&str, &str)]) -> Option<String>
where
    C: for<'b> Content<'b, Request<'b, &'b FluentArgs<'b>>, &'b FluentArgs<'b>>,
{
    let mut fluent_args = FluentArgs::new();
    for (name, value) in args {
        fluent_args.set(*name, *value);
    }
    let text = content.content(Request::new(key).args(&fluent_args))?;
    Some(text.replace(['\u{2068}', '\u{2069}'], ""))
}

pub fn localized_stage_name(localization: &Localization, stage: &StageMeta) -> String {
    format!(
        "{} {}",
        tr(
            localization,
            &format!("stage-category-{}-name", stage.category)
        ),
        stage.display_number
    )
}

pub fn script_error_message(localization: &Localization, error: &ScriptExecutionError) -> String {
    match error {
        ScriptExecutionError::InvalidMoveDirection { direction } => tr_with_args(
            localization,
            "stage-ui-error-invalid-move-direction",
            &[("direction", direction.as_str())],
        ),
        ScriptExecutionError::InvalidSleepDuration => {
            tr(localization, "stage-ui-error-invalid-sleep-duration")
        }
        ScriptExecutionError::Engine(message) => tr_with_args(
            localization,
            "stage-ui-error-engine",
            &[("message", message.as_str())],
        ),
        ScriptExecutionError::UnsupportedLanguage(language) => tr_with_args(
            localization,
            "stage-ui-error-unsupported-language",
            &[("language", language.as_str())],
        ),
        ScriptExecutionError::NonAsciiOutsideText { line, character } => {
            let line = line.to_string();
            if *character == '\u{3000}' {
                translate(
                    localization,
                    "stage-ui-error-non-ascii-space",
                    &[("line", &line)],
                )
            } else {
                translate(
                    localization,
                    "stage-ui-error-non-ascii",
                    &[("line", &line), ("character", &character.to_string())],
                )
            }
            .unwrap_or_else(|| error.to_string())
        }
        ScriptExecutionError::InvalidCommand(message) => message.clone(),
    }
}

#[cfg(test)]
mod stage_title_tests {
    use super::*;
    use crate::resources::stage_catalog::StageCatalog;
    use bevy::prelude::*;
    use bevy_fluent::{BundleAsset, FluentPlugin};

    #[test]
    fn category_titles_resolve_in_all_locales_and_use_display_order() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: format!("{}/assets", env!("CARGO_MANIFEST_DIR")),
                watch_for_changes_override: Some(false),
                ..default()
            },
            FluentPlugin,
        ));
        let handles: Vec<Handle<BundleAsset>> = ["ja-JP", "en-US", "zh-Hans"]
            .iter()
            .map(|locale| {
                app.world()
                    .resource::<AssetServer>()
                    .load(format!("locales/{locale}/main.ftl.ron"))
            })
            .collect();
        app.finish();
        app.cleanup();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            app.update();
            if handles.iter().all(|handle| {
                app.world()
                    .resource::<Assets<BundleAsset>>()
                    .get(handle)
                    .is_some()
            }) {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "locale assets did not load"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut stage = StageCatalog::load_from_assets()
            .stage_by_id(&"dig-03".into())
            .unwrap()
            .clone();
        // IDs are permanent; display numbers may differ after filtering/reordering.
        stage.display_number = 42;
        for (handle, expected) in handles.iter().zip(["ほる 42", "Dig 42", "挖掘 42"]) {
            let mut localization = Localization::new();
            localization.insert(
                handle,
                app.world()
                    .resource::<Assets<BundleAsset>>()
                    .get(handle)
                    .unwrap(),
            );
            assert_eq!(localized_stage_name(&localization, &stage), expected);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use fluent::{FluentBundle, FluentResource};
    use unic_langid::LanguageIdentifier;

    use super::translate;

    const LOCALES: [&str; 3] = ["en-US", "ja-JP", "zh-Hans"];

    fn main_ftl(locale: &str) -> String {
        let path = format!(
            "{}/assets/locales/{locale}/main.ftl",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{path}: {err}"))
    }

    fn bundle(locale: &str) -> FluentBundle<FluentResource> {
        let resource = FluentResource::try_new(main_ftl(locale))
            .unwrap_or_else(|(_, errors)| panic!("{locale} main.ftl: {errors:?}"));
        let id: LanguageIdentifier = locale.parse().unwrap();
        let mut bundle = FluentBundle::new(vec![id]);
        bundle.add_resource(resource).unwrap();
        bundle
    }

    fn values(text: &str) -> BTreeSet<&str> {
        text.split("{ $")
            .skip(1)
            .map(|rest| rest.split(" }").next().unwrap())
            .collect()
    }

    #[test]
    fn every_locale_has_every_blocks_text() {
        for locale in LOCALES {
            let bundle = bundle(locale);
            for (key, _) in keystone_blocks::ENGLISH {
                assert!(
                    bundle.get_message(key).and_then(|m| m.value()).is_some(),
                    "{locale} main.ftl has no {key}"
                );
            }
        }
    }

    #[test]
    fn english_blocks_texts_match_the_blocks() {
        let ftl = main_ftl("en-US");
        for (key, english) in keystone_blocks::ENGLISH {
            assert!(
                ftl.lines().any(|line| line == format!("{key} = {english}")),
                "en-US main.ftl should have `{key} = {english}`"
            );
        }
    }

    #[test]
    fn translations_use_the_same_values_as_english() {
        for locale in ["ja-JP", "zh-Hans"] {
            let ftl = main_ftl(locale);
            for (key, english) in keystone_blocks::ENGLISH {
                let prefix = format!("{key} = ");
                let line = ftl
                    .lines()
                    .find_map(|line| line.strip_prefix(prefix.as_str()))
                    .unwrap_or_else(|| panic!("{locale} main.ftl has no {key}"));
                assert_eq!(values(line), values(english), "{locale} {key}");
            }
        }
    }

    #[test]
    fn blocks_texts_fill_in_values_that_are_code() {
        let bundle = bundle("ja-JP");

        assert_eq!(
            translate(&bundle, "vpl-rhai-unexpected", &[("found", "`&&`")]).as_deref(),
            Some("ここに `&&` は書けません。")
        );
        assert_eq!(
            translate(
                &bundle,
                "vpl-rhai-at-line",
                &[("line", "2"), ("message", "`x = 1` ?")]
            )
            .as_deref(),
            Some("2行目: `x = 1` ?")
        );
        assert_eq!(translate(&bundle, "vpl-no-such-key", &[]), None);
    }

    #[test]
    fn every_blocks_text_formats_without_errors() {
        for locale in LOCALES {
            let bundle = bundle(locale);
            for (key, english) in keystone_blocks::ENGLISH {
                let args: Vec<(&str, &str)> =
                    values(english).into_iter().map(|v| (v, "x")).collect();
                let text = translate(&bundle, key, &args).unwrap();
                assert!(
                    !text.contains("{"),
                    "{locale} {key} left a value unfilled: {text}"
                );
            }
        }
    }

    #[test]
    fn non_ascii_script_errors_say_the_same_as_the_blocks() {
        for locale in LOCALES {
            let bundle = bundle(locale);
            for key in ["non-ascii", "non-ascii-space"] {
                let args = [("line", "2"), ("character", "ね")];
                let game = translate(&bundle, &format!("stage-ui-error-{key}"), &args);
                let blocks = translate(&bundle, &format!("vpl-{key}"), &args);

                assert!(game.is_some(), "{locale} has no stage-ui-error-{key}");
                assert_eq!(game, blocks, "{locale} {key}");
            }
        }
        assert_eq!(
            translate(
                &bundle("ja-JP"),
                "stage-ui-error-non-ascii",
                &[("line", "2"), ("character", "ね")]
            )
            .as_deref(),
            Some(
                "2行目: 「ね」は \"\" の中でだけ使えます。プログラムは半角の英数字と記号で書いてください。"
            )
        );
    }
}
