use bevy_fluent::prelude::Localization;
use fluent::FluentArgs;
use fluent_content::{Content, Request};

use crate::{
    resources::stage_catalog::StageMeta,
    util::script_types::{ScriptExecutionError, ValueKind, VariableProblem},
};

pub fn tr(localization: &Localization, key: &str) -> String {
    localization.content(key).unwrap_or_else(|| key.to_string())
}

pub fn tr_or(localization: &Localization, key: &str, fallback: &str) -> String {
    localization
        .content(key)
        .unwrap_or_else(|| fallback.to_string())
}

/// Values are parsed as a request. Use `translate` for user input or error
/// messages that may contain delimiters such as `.` or `&`.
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
        ScriptExecutionError::InvalidMoveDirection { direction } => translate(
            localization,
            "stage-ui-error-invalid-move-direction",
            &[("direction", direction.as_str())],
        )
        .unwrap_or_else(|| error.to_string()),
        ScriptExecutionError::InvalidSleepDuration => {
            tr(localization, "stage-ui-error-invalid-sleep-duration")
        }
        ScriptExecutionError::InvalidTurn { direction } => translate(
            localization,
            "stage-ui-error-invalid-turn",
            &[("direction", direction.as_str())],
        )
        .unwrap_or_else(|| error.to_string()),
        ScriptExecutionError::Engine(message) => translate(
            localization,
            "stage-ui-error-engine",
            &[("message", message.as_str())],
        )
        .unwrap_or_else(|| error.to_string()),
        ScriptExecutionError::UnsupportedLanguage(language) => translate(
            localization,
            "stage-ui-error-unsupported-language",
            &[("language", language.as_str())],
        )
        .unwrap_or_else(|| error.to_string()),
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
        ScriptExecutionError::Variable { name, problem } => {
            variable_message(localization, name, problem).unwrap_or_else(|| error.to_string())
        }
        ScriptExecutionError::InvalidCommand(message) => message.clone(),
    }
}

fn variable_message<C>(content: &C, name: &str, problem: &VariableProblem) -> Option<String>
where
    C: for<'b> Content<'b, Request<'b, &'b FluentArgs<'b>>, &'b FluentArgs<'b>>,
{
    let kind = |kind: &ValueKind| {
        let key = match kind {
            ValueKind::Number => "stage-ui-kind-number",
            ValueKind::Decimal => "stage-ui-kind-decimal",
            ValueKind::Text => "stage-ui-kind-text",
            ValueKind::TrueFalse => "stage-ui-kind-true-false",
            ValueKind::Direction => "stage-ui-kind-direction",
            ValueKind::Side => "stage-ui-kind-side",
        };
        translate(content, key, &[])
    };
    match problem {
        VariableProblem::NotSet => translate(
            content,
            "stage-ui-error-variable-not-set",
            &[("name", name)],
        ),
        VariableProblem::SetInside(block) => translate(
            content,
            "stage-ui-error-variable-set-inside",
            &[("name", name), ("block", block)],
        ),
        VariableProblem::SetInSomePaths => translate(
            content,
            "stage-ui-error-variable-set-in-some-paths",
            &[("name", name)],
        ),
        VariableProblem::DifferentKinds(first, second) => translate(
            content,
            "stage-ui-error-variable-different-kinds",
            &[
                ("name", name),
                ("first", &kind(first)?),
                ("second", &kind(second)?),
            ],
        ),
        VariableProblem::KindChanged { from, to } => translate(
            content,
            "stage-ui-error-variable-kind-changed",
            &[("name", name), ("from", &kind(from)?), ("to", &kind(to)?)],
        ),
    }
}

#[cfg(test)]
pub(crate) mod stage_title_tests {
    use super::*;
    use crate::resources::stage_catalog::StageCatalog;
    use bevy::prelude::*;
    use bevy_fluent::{BundleAsset, FluentPlugin};

    pub(crate) fn load_localizations() -> Vec<Localization> {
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
        handles
            .iter()
            .map(|handle| {
                let mut localization = Localization::new();
                localization.insert(
                    handle,
                    app.world()
                        .resource::<Assets<BundleAsset>>()
                        .get(handle)
                        .unwrap(),
                );
                localization
            })
            .collect()
    }

    #[test]
    fn category_titles_resolve_in_all_locales_and_use_display_order() {
        let mut stage = StageCatalog::load_from_assets()
            .stage_by_id(&"dig-03".into())
            .unwrap()
            .clone();
        // IDs are permanent; display numbers may differ after filtering/reordering.
        stage.display_number = 42;
        for (localization, expected) in
            load_localizations()
                .iter()
                .zip(["ほる 42", "Dig 42", "挖掘 42"])
        {
            assert_eq!(localized_stage_name(localization, &stage), expected);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use fluent::{FluentBundle, FluentResource};
    use unic_langid::LanguageIdentifier;

    use super::{script_error_message, stage_title_tests::load_localizations, translate};
    use crate::{
        resources::script_engine::{KeystoneScriptExecutor, RhaiScriptExecutor},
        util::script_types::{ScriptExecutionError, ScriptStepper},
    };

    #[test]
    fn script_errors_preserve_executor_messages() {
        let keystone = KeystoneScriptExecutor::default()
            .compile_step("loop", None)
            .err()
            .expect("loop needs a count");
        let rhai = RhaiScriptExecutor::default()
            .compile_step(r#"mov("right");"#, None)
            .err()
            .expect("mov is undefined");

        let localizations = load_localizations();
        for (error, separator) in [(keystone, '.'), (rhai, '&')] {
            let ScriptExecutionError::Engine(message) = &error else {
                panic!("unexpected error: {error:?}");
            };
            assert!(message.contains(separator), "{message}");
            for (localization, prefix) in localizations.iter().zip([
                "スクリプト実行エラー: ",
                "Script runtime error: ",
                "脚本运行错误: ",
            ]) {
                assert_eq!(
                    script_error_message(localization, &error),
                    format!("{prefix}{message}")
                );
            }
        }
    }

    #[test]
    fn script_errors_preserve_literal_arguments() {
        use ScriptExecutionError::*;

        let localizations = load_localizations();
        for value in [".&=?\"'{}\n日本語", "1.50", "01", ""] {
            let cases = [
                (
                    Engine(value.into()),
                    [
                        format!("スクリプト実行エラー: {value}"),
                        format!("Script runtime error: {value}"),
                        format!("脚本运行错误: {value}"),
                    ],
                ),
                (
                    InvalidMoveDirection {
                        direction: value.into(),
                    },
                    [
                        format!(
                            "move命令にはleft/top/right/downのいずれかを指定してください: {value}"
                        ),
                        format!("move() needs left/top/right/down but got \"{value}\"."),
                        format!("move命令必须指定 left/top/right/down 其中之一: {value}"),
                    ],
                ),
                (
                    InvalidTurn {
                        direction: value.into(),
                    },
                    [
                        format!(
                            "turn には left か right を書いてください。「{value}」は使えません。"
                        ),
                        format!("turn can only use left or right, not \"{value}\"."),
                        format!("turn 只能使用 left 或 right，不能使用「{value}」。"),
                    ],
                ),
                (
                    UnsupportedLanguage(value.into()),
                    [
                        format!("サポートされていないスクリプト言語です: {value}"),
                        format!("Script language \"{value}\" is not supported."),
                        format!("不支持的脚本语言: {value}"),
                    ],
                ),
            ];
            for (error, expected) in cases {
                for (localization, text) in localizations.iter().zip(expected) {
                    assert_eq!(script_error_message(localization, &error), text);
                }
            }
        }
    }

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

    const VARIABLE_KEYS: [&str; 11] = [
        "stage-ui-error-variable-not-set",
        "stage-ui-error-variable-set-inside",
        "stage-ui-error-variable-set-in-some-paths",
        "stage-ui-error-variable-different-kinds",
        "stage-ui-error-variable-kind-changed",
        "stage-ui-kind-number",
        "stage-ui-kind-decimal",
        "stage-ui-kind-text",
        "stage-ui-kind-true-false",
        "stage-ui-kind-direction",
        "stage-ui-kind-side",
    ];

    #[test]
    fn variable_texts_use_the_same_values_in_every_locale() {
        let english = main_ftl("en-US");
        for key in VARIABLE_KEYS {
            let prefix = format!("{key} = ");
            let line_of = |ftl: &str| {
                ftl.lines()
                    .find_map(|line| line.strip_prefix(prefix.as_str()))
                    .map(str::to_owned)
            };
            let english = line_of(&english).unwrap_or_else(|| panic!("en-US has no {key}"));
            for locale in ["ja-JP", "zh-Hans"] {
                let line =
                    line_of(&main_ftl(locale)).unwrap_or_else(|| panic!("{locale} has no {key}"));
                assert_eq!(values(&line), values(&english), "{locale} {key}");
            }
        }
    }

    #[test]
    fn every_variable_problem_reads_as_a_sentence() {
        use crate::util::script_types::{ValueKind, VariableProblem};

        let problems = [
            VariableProblem::NotSet,
            VariableProblem::SetInside("loop"),
            VariableProblem::SetInSomePaths,
            VariableProblem::DifferentKinds(ValueKind::Number, ValueKind::Text),
            VariableProblem::KindChanged {
                from: ValueKind::Decimal,
                to: ValueKind::Direction,
            },
            VariableProblem::KindChanged {
                from: ValueKind::TrueFalse,
                to: ValueKind::Side,
            },
        ];
        for locale in LOCALES {
            let bundle = bundle(locale);
            for problem in &problems {
                let text = super::variable_message(&bundle, "x", problem)
                    .unwrap_or_else(|| panic!("{locale} {problem:?} has no text"));
                assert!(!text.contains('{'), "{locale} {problem:?}: {text}");
                assert!(text.contains('x'), "{locale} {problem:?}: {text}");
            }
        }

        let ja = bundle("ja-JP");
        assert_eq!(
            super::variable_message(&ja, "x", &VariableProblem::SetInside("loop")).as_deref(),
            Some(
                "「x」は loop の中で作ったので、loop の外では使えません。loop の前で x = 0 のように作っておいてください。"
            )
        );
        assert_eq!(
            super::variable_message(
                &ja,
                "x",
                &VariableProblem::KindChanged {
                    from: ValueKind::Number,
                    to: ValueKind::Text
                }
            )
            .as_deref(),
            Some(
                "「x」には「数」が入っているので、「文字」は入れられません。別の名前の変数を使ってください。"
            )
        );
    }
}
