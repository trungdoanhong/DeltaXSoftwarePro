//! `plugins/starter/GSCRIPT.md`, the GScript reference of the plugin starter kit, is the
//! app's own reference (`Engine::gscript_reference`, what the editor and AI clients get)
//! written as Markdown for an AI assistant that makes a plugin without the app at hand. The
//! test fails when the file is not what the app would write now:
//! `UPDATE_FIXTURES=1 cargo test -p deltax-core --test plugin_starter` writes it again.
//!
//! The example the kit ships, `fixtures/plugins/starter-square.gscript`, runs here too;
//! `plugins/devhost/kit.test.ts` keeps the file equal to what the example writes.

use async_trait::async_trait;
use deltax_core::*;
use deltax_sim::{SimOptions, Simulator};
use std::fmt::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The robot whose commands the file lists; the others differ little (see the file's top).
const PROFILE: &str = "delta-x-3";

fn markdown(items: &[ReferenceItem]) -> String {
    let mut out = String::new();
    out.push_str(
        "# GScript reference\n\n\
         <!-- Generated from Delta X Software Pro (`UPDATE_FIXTURES=1 cargo test -p deltax-core \
         --test plugin_starter`). Do not edit. -->\n\n\
         GScript is the language of the programs a plugin writes with `app.saveProgram()` and \
         the user runs from the app's editor. A line is a G-code command for a device \
         (`G01 X10 Y20 Z-400 F100`), a statement of the language (`IF`, `WHILE`, `#Name = …`) \
         or a comment after `;`. Variables begin with `#`; `[expression]` puts a value into a \
         command (`G01 Z[#SafeZ]`). Lengths are millimetres in the robot's frame (Z is negative \
         below the robot), speeds mm/s.\n\n\
         The commands at the end are those of a Delta X 3. A Delta X 2 and a Delta X S take \
         the same moves; the app's editor checks a program against the robot it runs on. \
         *End effectors* at the very end gives the lines that switch the tool of each robot.\n\n\
         ## Expressions\n\n\
         Operators, lowest precedence first: `OR` `||`, `XOR` `^^`, `AND` `&&`, comparisons \
         (`==` `!=` `<=` `>=` `<` `>`, or `EQ` `NE` `LE` `GE` `LT` `GT`), `+` `-`, `*` `/` `%`, \
         `^` (power, right associative). Word operators need spaces around them. Parentheses \
         group. Division is not rounded (`7 / 2` is 3.5); dividing by zero stops the program. \
         A condition is true when it is not 0. A taught point `Pick` reads as `#Pick.X`, \
         `#Pick.Y`, `#Pick.Z`.\n\n\
         A built-in call stands on a line of its own and is written either way: \
         `assert(#A > 0, \"…\")` or `M98 Passert(#A > 0, \"…\")`.\n",
    );
    let sections = [
        (ReferenceCategory::Keyword, "Keywords"),
        (ReferenceCategory::Function, "Functions"),
        (ReferenceCategory::Primitive, "Built-in calls"),
        (ReferenceCategory::DeviceCommand, "Delta X 3 commands"),
    ];
    for (category, title) in sections {
        let mut section: Vec<&ReferenceItem> =
            items.iter().filter(|i| i.category == category).collect();
        if section.is_empty() {
            continue;
        }
        if category != ReferenceCategory::Keyword {
            section.sort_by_key(|i| i.name.to_lowercase());
        }
        write!(out, "\n## {title}\n").unwrap();
        for item in section {
            write!(
                out,
                "\n### {}\n\n`{}`\n\n{}\n",
                item.name,
                item.signature,
                item.summary.trim()
            )
            .unwrap();
            if let Some(example) = item.example.as_deref().filter(|e| !e.trim().is_empty()) {
                write!(out, "\n```gscript\n{}\n```\n", example.trim_end()).unwrap();
            }
        }
    }
    out
}

/// The lines of each `[[robot.tools]]` table of a profile file, by tool kind: the profile
/// list (`Engine::list_profiles`) does not give the line that selects a tool.
fn select_lines(profile: &str) -> Vec<(String, String)> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../profiles/{profile}.toml"));
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let mut found = Vec::new();
    let mut kind: Option<String> = None;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            kind = None;
        }
        let value = |key: &str| {
            line.strip_prefix(key)
                .and_then(|rest| rest.trim_start().strip_prefix('='))
                .map(|v| v.trim().trim_matches('"').to_string())
        };
        if let Some(k) = value("kind") {
            kind = Some(k);
        } else if let (Some(k), Some(select)) = (&kind, value("select")) {
            found.push((k.clone(), select));
        }
    }
    found
}

/// How a program switches the tool of each robot the app knows.
fn end_effectors(profiles: &[ProfileInfo]) -> String {
    let mut out = String::from(
        "\n## End effectors\n\n\
         The lines that select and switch the tool of each robot, as the app sends them. Select \
         the tool once near the top of a program, after `G28`; `on` and `off` then act on it. \
         A level (`{value}`) is a number in the range given. Give the tool time to grip or let \
         go before moving (`G04 P300` waits 300 ms).\n",
    );
    for profile in profiles.iter().filter(|p| p.kind == DeviceKind::Robot) {
        if profile.tools.is_empty() {
            continue;
        }
        let selects = select_lines(&profile.id);
        write!(
            out,
            "\n### {}\n\n| Tool | Select | On | On at a level | Off |\n|---|---|---|---|---|\n",
            profile.name
        )
        .unwrap();
        for tool in &profile.tools {
            let kind = serde_json::to_value(tool.kind).unwrap();
            let kind = kind.as_str().unwrap_or_default();
            let cell = |line: Option<&str>| line.map_or("–".to_string(), |l| format!("`{l}`"));
            let select = selects
                .iter()
                .find(|(k, _)| k == kind)
                .map(|(_, s)| s.as_str());
            let level = tool.on_value.as_deref().map(|line| match &tool.level {
                Some(range) => format!("`{line}` ({} to {})", range.min, range.max),
                None => format!("`{line}`"),
            });
            writeln!(
                out,
                "| {kind} | {} | {} | {} | {} |",
                cell(select),
                cell(tool.on.as_deref()),
                level.unwrap_or_else(|| "–".to_string()),
                cell(tool.off.as_deref())
            )
            .unwrap();
        }
    }
    out
}

#[tokio::test]
async fn the_starter_kit_has_the_apps_gscript_reference() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_dirs(dir.path().join("data"), dir.path().join("projects"))
        .await
        .unwrap();
    let items = engine.gscript_reference(Some(PROFILE.into()));
    assert!(items
        .iter()
        .any(|i| i.category == ReferenceCategory::DeviceCommand && i.name == "G01"));
    let mut profiles = engine.list_profiles();
    profiles.sort_by(|a, b| a.name.cmp(&b.name));
    let text = markdown(&items) + &end_effectors(&profiles);
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/starter/GSCRIPT.md");
    if std::env::var_os("UPDATE_FIXTURES").is_some() {
        std::fs::write(&path, &text).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == text,
        "plugins/starter/GSCRIPT.md is not the app's reference: \
         UPDATE_FIXTURES=1 cargo test -p deltax-core --test plugin_starter"
    );
}

/// Simulated robots, 200 times as fast as real ones.
struct FastSims(Mutex<Vec<Simulator>>);

#[async_trait]
impl LinkOpener for FastSims {
    async fn open(&self, config: &LinkConfig) -> Result<OpenLink> {
        let LinkConfig::Simulated { model } = config else {
            return Err(Error::unsupported("only simulators here"));
        };
        let options = SimOptions {
            time_scale: 200.0,
            start_homed: false,
        };
        let sim = Simulator::spawn(model, options)?;
        let link = sim.connect();
        self.0.lock().unwrap().push(sim);
        Ok(link)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_example_of_the_kit_runs_on_a_simulated_robot() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plugins/starter-square.gscript");
    let source = std::fs::read_to_string(path).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::with_links(
        dir.path().join("data"),
        dir.path().join("projects"),
        Arc::new(FastSims(Mutex::new(Vec::new()))),
    )
    .await
    .unwrap();
    let origin = || CommandOrigin::Manual;
    let robot = engine
        .start_demo(Some(PROFILE.into()), origin())
        .await
        .unwrap();
    assert_eq!(robot.config.id, "robot0", "the program names it");
    let checked = engine.gscript_validate(&source);
    assert!(checked.diagnostics.is_empty(), "{:?}", checked.diagnostics);
    let program = engine
        .create_program("Square", Some(source), origin())
        .unwrap();
    let options = RunOptions {
        default_device: None,
        from_line: None,
    };
    engine.run_program(&program.id, options, origin()).unwrap();
    let ended = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let worker = engine.list_workers().into_iter().next().expect("worker");
            if !worker.state.is_active() && worker.finished_at.is_some() {
                return worker;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the program ends");
    assert_eq!(ended.state, WorkerState::Completed, "{:?}", ended.error);
    // Back over the corner it began at, lifted.
    let state = engine.get_device("robot0").unwrap().state.robot.unwrap();
    let p = state.position.unwrap();
    assert_eq!((p.x, p.y, p.z), (-30.0, -30.0, -370.0));
}
