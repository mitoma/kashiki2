//! kashikishi の E2E テスト。
//!
//! `e2e/scenarios/*.jsonl` のシナリオを `kashikishi test` で再生し、
//! `e2e/snapshots/<シナリオ名>/` の期待値と比較する。
//! GPU を使うため通常の `cargo test` では実行せず、`mise r e2e` で実行する。
//! `UPDATE_SNAPSHOTS=1` を指定すると期待値を更新する。
//! `E2E_HEADED=1`（`mise r e2e-headed`）を指定すると、各シナリオをウィンドウで再生するだけで比較はしない。
//! `E2E_SELECT=1`（`mise r e2e-select` など）を指定すると、実行するシナリオをターミナルで選択できる。
//! 各スナップショット直前のフレーム時間は `performance.log` に記録されるが、マシン依存なので比較しない。

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

use image::{Rgba, RgbaImage};

/// 画素ごとのチャンネル差がこの値を超えたら差分のある画素とみなす
const CHANNEL_TOLERANCE: u8 = 8;
/// 差分のある画素の割合がこの値以下なら一致とみなす
const MAX_DIFF_PIXEL_RATIO: f64 = 0.005;

fn e2e_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("e2e")
}

fn scenarios() -> Vec<PathBuf> {
    let mut scenarios: Vec<PathBuf> = std::fs::read_dir(e2e_dir().join("scenarios"))
        .expect("read scenarios dir")
        .map(|entry| entry.expect("read scenario entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    scenarios.sort();
    scenarios
}

fn scenario_name(scenario: &Path) -> String {
    scenario
        .file_stem()
        .expect("scenario file name")
        .to_string_lossy()
        .to_string()
}

/// 実行するシナリオをターミナルで対話的に選ばせる
fn select_scenarios(scenarios: Vec<PathBuf>) -> Vec<PathBuf> {
    let names: Vec<String> = scenarios.iter().map(|path| scenario_name(path)).collect();
    let selected = inquire::MultiSelect::new("実行するシナリオを選択してください", names)
        .with_page_size(20)
        .raw_prompt()
        .expect("failed to select scenarios");
    selected
        .into_iter()
        .map(|option| scenarios[option.index].clone())
        .collect()
}

fn file_names(dir: &Path) -> BTreeSet<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return BTreeSet::new();
    };
    entries
        .map(|entry| entry.expect("read snapshot entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext == "png" || ext == "txt")
        })
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().to_string()))
        .filter(|name| !name.ends_with(".diff.png"))
        .collect()
}

fn run_scenario(
    scenario: &Path,
    snapshot_dir: &Path,
    headed: bool,
    frame_ms: Option<u32>,
) -> Result<(), String> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kashikishi"));
    command.arg("test").arg("--scenario").arg(scenario);
    if let Some(frame_ms) = frame_ms {
        command.arg("--frame-ms").arg(frame_ms.to_string());
    }
    if headed {
        command.arg("--headed");
    } else {
        command.arg("--snapshot-dir").arg(snapshot_dir);
    }
    let output = command
        .output()
        .map_err(|err| format!("failed to run kashikishi: {err}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "kashikishi test failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ))
    }
}

fn compare_text(expected: &Path, actual: &Path) -> Result<(), String> {
    // git の autocrlf で改行コードが変わることがあるので正規化して比較する
    let read = |path: &Path| {
        std::fs::read_to_string(path)
            .map(|s| s.replace("\r\n", "\n"))
            .map_err(|err| format!("failed to read {}: {err}", path.display()))
    };
    let (expected_text, actual_text) = (read(expected)?, read(actual)?);
    if expected_text == actual_text {
        Ok(())
    } else {
        Err(format!(
            "text mismatch: {}\n--- expected\n{expected_text}\n--- actual\n{actual_text}",
            actual.display()
        ))
    }
}

fn compare_image(expected: &Path, actual: &Path) -> Result<(), String> {
    let open = |path: &Path| {
        image::open(path)
            .map(|image| image.to_rgba8())
            .map_err(|err| format!("failed to open {}: {err}", path.display()))
    };
    let (expected_image, actual_image) = (open(expected)?, open(actual)?);
    if expected_image.dimensions() != actual_image.dimensions() {
        return Err(format!(
            "image size mismatch: {} expected {:?} but {:?}",
            actual.display(),
            expected_image.dimensions(),
            actual_image.dimensions()
        ));
    }

    let (width, height) = expected_image.dimensions();
    let mut diff_image = RgbaImage::new(width, height);
    let mut diff_pixels = 0u64;
    for (x, y, expected_pixel) in expected_image.enumerate_pixels() {
        let actual_pixel = actual_image.get_pixel(x, y);
        let differs = expected_pixel
            .0
            .iter()
            .zip(actual_pixel.0.iter())
            .any(|(e, a)| e.abs_diff(*a) > CHANNEL_TOLERANCE);
        if differs {
            diff_pixels += 1;
            diff_image.put_pixel(x, y, Rgba([255, 0, 0, 255]));
        } else {
            // 一致した画素は暗いグレーにして差分の位置を見やすくする
            let [r, g, b, _] = actual_pixel.0;
            let gray = ((r as u16 + g as u16 + b as u16) / 12) as u8;
            diff_image.put_pixel(x, y, Rgba([gray, gray, gray, 255]));
        }
    }

    let ratio = diff_pixels as f64 / (width as u64 * height as u64) as f64;
    if ratio <= MAX_DIFF_PIXEL_RATIO {
        return Ok(());
    }
    let diff_path = actual.with_extension("diff.png");
    let _ = diff_image.save(&diff_path);
    Err(format!(
        "image mismatch: {} ({diff_pixels} pixels, {:.3}% differ). diff: {}",
        actual.display(),
        ratio * 100.0,
        diff_path.display()
    ))
}

fn compare_snapshots(expected_dir: &Path, actual_dir: &Path) -> Vec<String> {
    let expected_names = file_names(expected_dir);
    let actual_names = file_names(actual_dir);
    let mut errors = Vec::new();
    for name in expected_names.difference(&actual_names) {
        errors.push(format!("snapshot not taken: {name}"));
    }
    for name in actual_names.difference(&expected_names) {
        errors.push(format!(
            "unexpected snapshot: {name} (run with UPDATE_SNAPSHOTS=1 to accept)"
        ));
    }
    for name in expected_names.intersection(&actual_names) {
        let (expected, actual) = (expected_dir.join(name), actual_dir.join(name));
        let result = if name.ends_with(".png") {
            compare_image(&expected, &actual)
        } else {
            compare_text(&expected, &actual)
        };
        if let Err(err) = result {
            errors.push(err);
        }
    }
    errors
}

fn update_snapshots(expected_dir: &Path, actual_dir: &Path) -> Result<(), String> {
    if expected_dir.exists() {
        std::fs::remove_dir_all(expected_dir).map_err(|err| err.to_string())?;
    }
    std::fs::create_dir_all(expected_dir).map_err(|err| err.to_string())?;
    for name in file_names(actual_dir) {
        std::fs::copy(actual_dir.join(&name), expected_dir.join(&name))
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

#[test]
#[ignore = "GPU が必要なため `mise r e2e` で実行する"]
fn e2e_scenarios() {
    let update = std::env::var("UPDATE_SNAPSHOTS").is_ok_and(|v| v == "1");
    let headed = std::env::var("E2E_HEADED").is_ok_and(|v| v == "1");
    let select = std::env::var("E2E_SELECT").is_ok_and(|v| v == "1");
    let actual_root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("e2e");
    let scenarios = scenarios();
    assert!(!scenarios.is_empty(), "no scenario found");
    let scenarios = if select {
        select_scenarios(scenarios)
    } else {
        scenarios
    };
    assert!(!scenarios.is_empty(), "no scenario selected");

    let mut failures = Vec::new();
    for scenario in scenarios {
        let name = scenario_name(&scenario);
        let actual_dir = actual_root.join(&name);
        let expected_dir = e2e_dir().join("snapshots").join(&name);

        if headed {
            println!("replaying {name} in a window");
        }
        if let Err(err) = run_scenario(&scenario, &actual_dir, headed, None) {
            failures.push(format!("[{name}] {err}"));
            continue;
        }
        // ウィンドウでの再生は目視確認用なので、スナップショットを撮らず比較もしない
        if headed {
            continue;
        }
        // フレーム時間はマシン依存なので比較せず、`--nocapture` で確認できるよう表示だけする
        if let Ok(performance) = std::fs::read_to_string(actual_dir.join("performance.log")) {
            for line in performance.lines() {
                println!("[{name}] {line}");
            }
        }
        if update {
            if let Err(err) = update_snapshots(&expected_dir, &actual_dir) {
                failures.push(format!("[{name}] failed to update snapshots: {err}"));
            }
            continue;
        }
        failures.extend(
            compare_snapshots(&expected_dir, &actual_dir)
                .into_iter()
                .map(|err| format!("[{name}] {err}")),
        );
    }

    assert!(
        failures.is_empty(),
        "e2e scenarios failed:\n{}",
        failures.join("\n")
    );
}

#[test]
#[ignore = "GPU が必要なため `mise r e2e` で実行する"]
fn tag_filter_toggle_preserves_following_rows() {
    if std::env::var("E2E_HEADED").is_ok_and(|v| v == "1")
        || std::env::var("E2E_SELECT").is_ok_and(|v| v == "1")
    {
        return;
    }
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("tag_filter_toggle_{}", std::process::id()));
    let scenario = root.join("scenario.jsonl");
    let snapshots = root.join("snapshots");
    std::fs::create_dir_all(&root).expect("create tag filter test directory");
    std::fs::write(
        &scenario,
        r#"{"Command":["mode","tagbase","None"]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["tagbase-memo","filter-tags-ui","None"]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["edit","next","None"]}
{"Command":["edit","next","None"]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"before"}]}
{"Keytype":" "}
{"Command":["action_recorder","wait",{"Integer":32}]}
{"Command":["action_recorder","snapshot",{"String":"checking"}]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"checked"}]}
{"ImeInput":" "}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"unchecked"}]}
{"Command":["system","exit","None"]}
"#,
    )
    .expect("write tag filter scenario");
    run_scenario(&scenario, &snapshots, false, None).expect("run tag filter scenario");

    let read_image = |name| {
        image::open(snapshots.join(format!("{name}.png")))
            .expect("open tag filter snapshot")
            .to_rgba8()
    };
    let before = read_image("before");
    let [checking, checked, unchecked] = ["checking", "checked", "unchecked"].map(read_image);
    assert!(checked != before, "the checked mark must be visible");

    // 800×600 の既定ウィンドウで、scratch とその次の todo の間は y=360。
    let following_rows = |image: &RgbaImage| {
        image::imageops::crop_imm(image, 0, 360, image.width(), image.height() - 360).to_image()
    };
    let expected_rows = following_rows(&before);
    for (name, image, marker) in [
        ("checking", &checking, 'x'),
        ("checked", &checked, 'x'),
        ("unchecked", &unchecked, ' '),
    ] {
        let text = std::fs::read_to_string(snapshots.join(format!("{name}.txt"))).unwrap();
        assert!(text.contains(&format!(r#"[{marker}] scratch\n[ ] todo\n[ ] works\n"#)));
        assert!(
            following_rows(image) == expected_rows,
            "rows after scratch changed in {name}: {}",
            snapshots.display()
        );
    }
    assert!(
        unchecked == before,
        "unchecking must restore the original image"
    );
}

#[test]
#[ignore = "GPU が必要なため `mise r e2e` で実行する"]
fn editor_controls_overlay_changes_the_document_without_taking_focus() {
    if std::env::var("E2E_HEADED").is_ok_and(|v| v == "1")
        || std::env::var("E2E_SELECT").is_ok_and(|v| v == "1")
    {
        return;
    }
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("editor_controls_{}", std::process::id()));
    let scenario = root.join("scenario.jsonl");
    let snapshots = root.join("snapshots");
    std::fs::create_dir_all(&root).expect("create editor controls test directory");
    std::fs::write(
        &scenario,
        r#"{"Command":["mode","tagbase","None"]}
{"Command":["tagbase-memo","add-memo","None"]}
{"ImeInput":"パネルの背景は半透明です。\n重なった本文が透けて見えます。\n文字とボタンは従来どおりの表示です。\n文字サイズや行間を調整できます。\nF9 キーでパネルを開閉できます。"}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"before"}]}
{"Command":["kashikishi","toggle-editor-controls","None"]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"open"}]}
{"Command":["world","move-to-click",{"Point":[200.0,363.0]}]}
{"Command":["world","move-to-click",{"Point":[342.0,468.0]}]}
{"Command":["edit","buffer-last","None"]}
{"ImeInput":"control-panel-focus"}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"changed"}]}
{"Command":["world","move-to-click",{"Point":[342.0,324.0]}]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"closed"}]}
{"Command":["system","exit","None"]}
"#,
    )
    .expect("write editor controls scenario");
    run_scenario(&scenario, &snapshots, false, None).expect("run editor controls scenario");

    let read = |name| std::fs::read_to_string(snapshots.join(format!("{name}.txt"))).unwrap();
    assert_eq!(
        read("before"),
        read("open"),
        "the panel must not take focus"
    );
    let changed = read("changed");
    assert!(changed.contains("[0] TextEdit\n    direction: vertical"));
    assert!(changed.contains("control-panel-focus"));
    assert_eq!(changed, read("closed"));

    let read_image = |name| {
        image::open(snapshots.join(format!("{name}.png")))
            .unwrap()
            .to_rgba8()
    };
    let [before, open, updated, closed] = ["before", "open", "changed", "closed"].map(read_image);
    assert_ne!(open.get_pixel(345, 320), before.get_pixel(345, 320));
    assert_ne!(updated.get_pixel(345, 320), closed.get_pixel(345, 320));

    // 書字方向ボタンの右側で、背後の文書が背景色に近づきつつも残ることを確認する。
    let background = before.get_pixel(0, 0)[1];
    let attenuated_pixels = (340..385)
        .flat_map(|y| (238..329).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let source = before.get_pixel(x, y)[1].abs_diff(background);
            let blended = open.get_pixel(x, y)[1].abs_diff(background);
            source > 30 && blended > 8 && blended < source - 8
        })
        .count();
    assert!(
        attenuated_pixels > 100,
        "document must show through the panel background: {attenuated_pixels} blended pixels"
    );

    for (x, y) in [(240, 363), (345, 330)] {
        assert_eq!(
            open.get_pixel(x, y),
            before.get_pixel(x, y),
            "button padding at ({x}, {y})"
        );
    }

    // 800×600 の画面で、ボタンや文字と重ならない位置から枠の四辺を確認する。
    for (x, y) in [(12, 420), (387, 420), (120, 283), (120, 587)] {
        let border = open.get_pixel(x, y);
        assert_ne!(border, before.get_pixel(x, y), "border at ({x}, {y})");
        assert_eq!(
            border,
            updated.get_pixel(x, y),
            "updated border at ({x}, {y})"
        );
    }
}

#[test]
#[ignore = "GPU が必要なため `mise r e2e` で実行する"]
fn closing_modal_fades_over_the_parent_modal() {
    if std::env::var("E2E_HEADED").is_ok_and(|v| v == "1")
        || std::env::var("E2E_SELECT").is_ok_and(|v| v == "1")
    {
        println!("skipping headless modal fade check in headed or scenario selection mode");
        return;
    }
    let root =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("modal_fade_{}", std::process::id()));
    let scenario = root.join("scenario.jsonl");
    let snapshots = root.join("snapshots");
    std::fs::create_dir_all(&root).expect("create modal fade test directory");
    std::fs::write(
        &scenario,
        r#"{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["system","command-palette","None"]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"parent"}]}
{"Command":["system","command-palette","None"]}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"ImeInput":"help"}
{"Command":["action_recorder","wait",{"Integer":1500}]}
{"Command":["action_recorder","snapshot",{"String":"child"}]}
{"Command":["world","remove-current","None"]}
{"Command":["action_recorder","snapshot",{"String":"close"}]}
{"Command":["action_recorder","wait",{"Integer":100}]}
{"Command":["action_recorder","snapshot",{"String":"early"}]}
{"Command":["action_recorder","wait",{"Integer":150}]}
{"Command":["action_recorder","snapshot",{"String":"middle"}]}
{"Command":["action_recorder","wait",{"Integer":125}]}
{"Command":["action_recorder","snapshot",{"String":"late"}]}
{"Command":["action_recorder","wait",{"Integer":200}]}
{"Command":["action_recorder","snapshot",{"String":"finished"}]}
{"Command":["system","exit","None"]}
"#,
    )
    .expect("write modal fade scenario");
    run_scenario(&scenario, &snapshots, false, Some(25)).expect("run modal fade scenario");

    let read_image = |name: &str| {
        image::open(snapshots.join(format!("{name}.png")))
            .expect("open modal fade snapshot")
            .to_rgba8()
    };
    let parent = read_image("parent");
    let child = read_image("child");
    let finished = read_image("finished");
    assert!(parent == finished, "the parent modal should be restored");
    assert!(
        std::fs::read_to_string(snapshots.join("child.txt"))
            .unwrap()
            .contains("modal_models: 2")
    );
    assert!(
        std::fs::read_to_string(snapshots.join("close.txt"))
            .unwrap()
            .contains("modal_models: 1")
    );

    let mut brighter = Vec::new();
    let mut darker = Vec::new();
    for (x, y, parent_pixel) in parent.enumerate_pixels() {
        let brightness = |pixel: &Rgba<u8>| pixel.0[..3].iter().map(|&v| i32::from(v)).sum::<i32>();
        let difference = brightness(child.get_pixel(x, y)) - brightness(parent_pixel);
        if difference > 30 {
            brighter.push((x, y));
        } else if difference < -30 {
            darker.push((x, y));
        }
    }

    let frames = ["close", "early", "middle", "late"].map(read_image);
    for mask in [&brighter, &darker] {
        assert!(mask.len() > 100, "the modal must change visible pixels");
        let distance = |image: &RgbaImage| -> u64 {
            mask.iter()
                .map(|&(x, y)| {
                    image.get_pixel(x, y).0[..3]
                        .iter()
                        .zip(&finished.get_pixel(x, y).0[..3])
                        .map(|(a, b)| u64::from(a.abs_diff(*b)))
                        .sum::<u64>()
                })
                .sum()
        };
        let initial = distance(&child);
        let [close, early, middle, late] = frames.each_ref().map(distance);
        assert!(close >= initial * 98 / 100, "modal disappeared on close");
        assert!(early < close && early > close * 65 / 100);
        assert!(middle < early && middle > close * 25 / 100);
        assert!(late < middle && late > close * 5 / 100);
    }
}
