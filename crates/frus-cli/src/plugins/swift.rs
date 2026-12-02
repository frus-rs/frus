// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The plugins' Swift and Objective-C for macOS and iOS (milestone 863): compiled with the
//! connector's Swift runtime into one static library, linked into the program with the
//! frameworks the plugins name.
//!
//! - `swiftc` compiles the runtime (`swift/FrusPluginRuntime.swift`), a registry this module
//!   writes (each plugin's name and its `handler` class, so a misnamed handler is a compile
//!   error) and every plugin's `.swift` files into one module, `FrusPlugins`, and writes the
//!   Objective-C header for it.
//! - `clang` compiles each `.m` file, with that header on its path (an Objective-C handler
//!   conforms to `FrusPluginHandler`).
//! - `libtool` makes one library of the lot, named by a hash of its bytes, so that a change
//!   in any plugin's code changes the link line and cargo links again.
//! - The program is linked with `-force_load` (the runtime is found by name at run time, so
//!   nothing references it and the linker would drop it), the Swift libraries' folders, and
//!   `-framework` for each framework.
//!
//! This runs on a Mac only (Xcode's command-line tools); the plans are tested anywhere.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::{Apple, Platform, Plugin};

/// The connector's Swift runtime.
pub(crate) const RUNTIME: &str = include_str!("../../swift/FrusPluginRuntime.swift");

/// The module the plugins' Swift is compiled into.
const MODULE: &str = "FrusPlugins";

/// What one Apple platform's build takes from the plugins.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Sources {
    pub swift: Vec<PathBuf>,
    pub objc: Vec<PathBuf>,
    pub frameworks: Vec<String>,
    /// `(plugin, handler, whether its plugin has Swift)`.
    pub handlers: Vec<(String, String, bool)>,
}

impl Sources {
    pub(crate) fn is_empty(&self) -> bool {
        self.swift.is_empty() && self.objc.is_empty() && self.handlers.is_empty()
    }
}

/// What `plugins` bring to `platform` (iOS or macOS): `apple` and the platform's own table,
/// the latter's handler winning.
pub(crate) fn sources(plugins: &[Plugin], platform: Platform) -> Result<Sources, String> {
    let mut found = Sources::default();
    for plugin in plugins {
        let own: &Apple = match platform {
            Platform::Ios => &plugin.ios,
            Platform::Macos => &plugin.macos,
            _ => continue,
        };
        let mut swift = Vec::new();
        let mut objc = Vec::new();
        for table in [&plugin.apple, own] {
            for dir in &table.swift {
                swift.extend(files_in(&plugin.root.join(dir), "swift", plugin)?);
            }
            for dir in &table.objc {
                objc.extend(files_in(&plugin.root.join(dir), "m", plugin)?);
            }
            for framework in &table.frameworks {
                if !found.frameworks.contains(framework) {
                    found.frameworks.push(framework.clone());
                }
            }
        }
        if let Some(handler) = own.handler.as_ref().or(plugin.apple.handler.as_ref()) {
            found
                .handlers
                .push((plugin.name.clone(), handler.clone(), !swift.is_empty()));
        }
        found.swift.extend(swift);
        found.objc.extend(objc);
    }
    Ok(found)
}

/// The files below `dir` with the extension `ext`, sorted; `dir` must be there.
fn files_in(dir: &Path, ext: &str, plugin: &Plugin) -> Result<Vec<PathBuf>, String> {
    if !dir.is_dir() {
        return Err(format!(
            "{} {} declares the source folder {}, which is not there",
            plugin.name,
            plugin.version,
            dir.display()
        ));
    }
    let mut found = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == ext) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// The registry the runtime is compiled with: each plugin's name and how to make its handler.
/// A Swift handler is named as a type, so a wrong name does not compile; an Objective-C one is
/// found by name at run time.
pub(crate) fn registry(handlers: &[(String, String, bool)]) -> String {
    let mut text = String::from(
        "// Written by frus build: each plugin's name and its handler (milestone 863).\n\
         import Foundation\n\n\
         let frusPluginHandlers: [String: () -> FrusPluginHandler?] = [",
    );
    if handlers.is_empty() {
        text.push_str(":]\n");
        return text;
    }
    text.push('\n');
    for (plugin, handler, swift) in handlers {
        if *swift {
            text.push_str(&format!("    {plugin:?}: {{ {handler}() }},\n"));
        } else {
            text.push_str(&format!(
                "    {plugin:?}: {{ (NSClassFromString({handler:?}) as? NSObject.Type)?.init() \
                 as? FrusPluginHandler }},\n"
            ));
        }
    }
    text.push_str("]\n");
    text
}

/// Swift's name for a Rust Apple target, with the oldest system frus builds for.
pub(crate) fn swift_target(rust_target: &str) -> Result<(String, &'static str), String> {
    let (target, sdk) = match rust_target {
        "aarch64-apple-darwin" => ("arm64-apple-macosx11.0", "macosx"),
        "x86_64-apple-darwin" => ("x86_64-apple-macosx10.15", "macosx"),
        "aarch64-apple-ios" => ("arm64-apple-ios13.0", "iphoneos"),
        "aarch64-apple-ios-sim" => ("arm64-apple-ios13.0-simulator", "iphonesimulator"),
        "x86_64-apple-ios" => ("x86_64-apple-ios13.0-simulator", "iphonesimulator"),
        other => {
            return Err(format!(
                "{other} is not an Apple target frus compiles Swift for"
            ))
        }
    };
    Ok((target.to_string(), sdk))
}

/// Where the tools are: the SDK, and the Swift libraries' folder of the toolchain.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Toolchain {
    pub sdk_name: &'static str,
    pub sdk: PathBuf,
    /// `<toolchain>/usr/lib/swift/<platform>`: the compatibility libraries Swift's objects ask
    /// the linker for.
    pub swift_lib: PathBuf,
}

impl Toolchain {
    /// Xcode's, asked of `xcrun`.
    pub(crate) fn find(rust_target: &str) -> Result<Toolchain, String> {
        let (_, sdk_name) = swift_target(rust_target)?;
        let ask = |args: &[&str]| -> Result<PathBuf, String> {
            let output = Command::new("xcrun")
                .args(args)
                .output()
                .map_err(|e| format!("could not run xcrun ({e}): Swift needs Xcode's command-line tools (xcode-select --install)"))?;
            if !output.status.success() {
                return Err(format!(
                    "xcrun {} failed: {}",
                    args.join(" "),
                    String::from_utf8_lossy(&output.stderr).trim()
                ));
            }
            Ok(PathBuf::from(
                String::from_utf8_lossy(&output.stdout).trim(),
            ))
        };
        let sdk = ask(&["--sdk", sdk_name, "--show-sdk-path"])?;
        let swiftc = ask(&["--sdk", sdk_name, "--find", "swiftc"])?;
        let toolchain = swiftc
            .parent()
            .and_then(Path::parent)
            .ok_or("swiftc is not in a toolchain")?
            .to_path_buf();
        Ok(Toolchain {
            sdk_name,
            sdk,
            swift_lib: toolchain.join("lib").join("swift").join(sdk_name),
        })
    }
}

/// The commands that make the library, in order, and the link arguments for the program.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plan {
    pub commands: Vec<Vec<String>>,
    /// The library `libtool` writes; renamed after its hash by [`build`].
    pub library: PathBuf,
    pub frameworks: Vec<String>,
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

/// The commands for `sources` on `rust_target`, working in `work`, the runtime and the
/// registry written there by [`build`].
pub(crate) fn plan(
    sources: &Sources,
    rust_target: &str,
    tools: &Toolchain,
    work: &Path,
) -> Result<Plan, String> {
    let (target, _) = swift_target(rust_target)?;
    let sdk = text(&tools.sdk);
    let swift_lib = work.join(format!("lib{MODULE}Swift.a"));
    let header = work.join(format!("{MODULE}-Swift.h"));
    let mut swiftc: Vec<String> = [
        "xcrun",
        "--sdk",
        tools.sdk_name,
        "swiftc",
        "-parse-as-library",
        "-emit-library",
        "-static",
        "-module-name",
        MODULE,
        "-swift-version",
        "5",
        "-O",
        "-whole-module-optimization",
        "-target",
        &target,
        "-sdk",
        &sdk,
        "-emit-objc-header",
        "-emit-objc-header-path",
        &text(&header),
        "-o",
        &text(&swift_lib),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    swiftc.push(text(&work.join("FrusPluginRuntime.swift")));
    swiftc.push(text(&work.join("FrusPluginRegistry.swift")));
    swiftc.extend(sources.swift.iter().map(|p| text(p)));
    let mut commands = vec![swiftc];
    let mut objects = vec![text(&swift_lib)];
    for (index, file) in sources.objc.iter().enumerate() {
        let object = work.join(format!("objc{index}.o"));
        commands.push(
            [
                "xcrun",
                "--sdk",
                tools.sdk_name,
                "clang",
                "-c",
                "-fobjc-arc",
                "-fmodules",
                "-O2",
                "-target",
                &target,
                "-isysroot",
                &sdk,
                "-I",
                &text(work),
                &text(file),
                "-o",
                &text(&object),
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        );
        objects.push(text(&object));
    }
    let library = work.join(format!("lib{MODULE}.a"));
    let mut libtool: Vec<String> = ["xcrun", "libtool", "-static", "-o", &text(&library)]
        .iter()
        .map(|s| s.to_string())
        .collect();
    libtool.extend(objects);
    commands.push(libtool);
    Ok(Plan {
        commands,
        library,
        frameworks: sources.frameworks.clone(),
    })
}

/// The arguments the program's link takes for `library`.
pub(crate) fn link_args(library: &Path, frameworks: &[String], tools: &Toolchain) -> Vec<String> {
    let mut args = vec![
        format!("-Wl,-force_load,{}", library.display()),
        format!(
            "-L{}",
            tools.sdk.join("usr").join("lib").join("swift").display()
        ),
        format!("-L{}", tools.swift_lib.display()),
        "-L/usr/lib/swift".to_string(),
        "-Wl,-rpath,/usr/lib/swift".to_string(),
        "-framework".to_string(),
        "Foundation".to_string(),
    ];
    for framework in frameworks {
        if framework != "Foundation" {
            args.push("-framework".into());
            args.push(framework.clone());
        }
    }
    args
}

/// Compiles the plugins' Swift and Objective-C for `rust_target` in `work`: the link arguments
/// for the program, or none when no plugin has an Apple side.
pub(crate) fn build(
    plugins: &[Plugin],
    platform: Platform,
    rust_target: &str,
    work: &Path,
) -> Result<Vec<String>, String> {
    let sources = sources(plugins, platform)?;
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    let tools = Toolchain::find(rust_target)?;
    // Built before from the same inputs: the same library.
    let fingerprint = fingerprint(&sources, rust_target, &tools);
    let kept = std::fs::read_to_string(work.join("library"))
        .ok()
        .map(PathBuf::from);
    if std::fs::read_to_string(work.join("fingerprint"))
        .ok()
        .as_deref()
        == Some(&fingerprint)
    {
        if let Some(library) = kept.filter(|l| l.is_file()) {
            return Ok(link_args(&library, &sources.frameworks, &tools));
        }
    }
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    std::fs::write(work.join("FrusPluginRuntime.swift"), RUNTIME).map_err(|e| e.to_string())?;
    std::fs::write(
        work.join("FrusPluginRegistry.swift"),
        registry(&sources.handlers),
    )
    .map_err(|e| e.to_string())?;
    crate::report::say(&format!(
        "Compiling the plugins' Swift ({})…",
        sources
            .handlers
            .iter()
            .map(|(p, _, _)| p.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    let plan = plan(&sources, rust_target, &tools, work)?;
    for command in &plan.commands {
        let output = Command::new(&command[0])
            .args(&command[1..])
            .output()
            .map_err(|e| format!("could not run {}: {e}", command[0]))?;
        if !output.status.success() {
            return Err(format!(
                "{} failed:\n{}{}",
                command[3.min(command.len() - 1)],
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    // Named by its bytes: a new library is a new link line, which cargo links again for.
    let bytes = std::fs::read(&plan.library).map_err(|e| e.to_string())?;
    let named = work.join(format!("lib{MODULE}-{}.a", super::fnv_bytes(&bytes)));
    std::fs::rename(&plan.library, &named).map_err(|e| e.to_string())?;
    std::fs::write(work.join("library"), named.display().to_string()).map_err(|e| e.to_string())?;
    std::fs::write(work.join("fingerprint"), fingerprint).map_err(|e| e.to_string())?;
    Ok(link_args(&named, &plan.frameworks, &tools))
}

/// What the library is made from, as text: every source's path, size and time, the registry,
/// the runtime and the tools.
fn fingerprint(sources: &Sources, rust_target: &str, tools: &Toolchain) -> String {
    let mut text = format!(
        "{rust_target}\n{}\n{}\n{}\n{:?}\n",
        tools.sdk.display(),
        super::fnv(RUNTIME),
        super::fnv(&registry(&sources.handlers)),
        sources.frameworks
    );
    for file in sources.swift.iter().chain(&sources.objc) {
        let meta = std::fs::metadata(file).ok();
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        text.push_str(&format!(
            "{} {} {modified}\n",
            file.display(),
            meta.map(|m| m.len()).unwrap_or(0)
        ));
    }
    text
}

/// The link arguments for `project`'s desktop program on this Mac, its plugins' Swift
/// compiled; none when no plugin has a macOS side.
pub(crate) fn for_desktop(project: &crate::project::Project) -> Result<Vec<String>, String> {
    let plugins = super::load(project, Platform::Macos.default_target())?;
    for_desktop_with(project, &plugins)
}

/// [`for_desktop`] with the plugins already read (`frus run`'s hot reload reads them once).
pub(crate) fn for_desktop_with(
    project: &crate::project::Project,
    plugins: &[Plugin],
) -> Result<Vec<String>, String> {
    let target = Platform::Macos.default_target();
    let work = project
        .target_dir()?
        .join("frus-swift")
        .join(&project.package);
    build(plugins, Platform::Macos, target, &work)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools() -> Toolchain {
        Toolchain {
            sdk_name: "macosx",
            sdk: PathBuf::from("/sdk/MacOSX.sdk"),
            swift_lib: PathBuf::from("/xc/usr/lib/swift/macosx"),
        }
    }

    fn plugin(root: &Path, name: &str, apple: Apple, macos: Apple) -> Plugin {
        Plugin {
            name: name.into(),
            version: "0.1.0".into(),
            root: root.to_path_buf(),
            apple,
            macos,
            ..Plugin::default()
        }
    }

    #[test]
    fn the_registry_names_swift_types_and_finds_objective_c_by_name() {
        let text = registry(&[
            ("battery-plugin".into(), "BatteryPlugin".into(), true),
            ("old-plugin".into(), "OldPlugin".into(), false),
        ]);
        assert!(
            text.contains(r#""battery-plugin": { BatteryPlugin() },"#),
            "{text}"
        );
        assert!(text.contains(r#"NSClassFromString("OldPlugin")"#), "{text}");
        // No plugin: still a dictionary literal Swift accepts.
        assert!(registry(&[]).ends_with("= [:]\n"));
    }

    #[test]
    fn swift_targets_follow_rust_s() {
        assert_eq!(
            swift_target("aarch64-apple-darwin").unwrap(),
            ("arm64-apple-macosx11.0".into(), "macosx")
        );
        assert_eq!(swift_target("aarch64-apple-ios").unwrap().1, "iphoneos");
        assert_eq!(
            swift_target("aarch64-apple-ios-sim").unwrap().0,
            "arm64-apple-ios13.0-simulator"
        );
        assert!(swift_target("x86_64-pc-windows-msvc").is_err());
    }

    #[test]
    fn the_plan_compiles_swift_then_objective_c_into_one_library() {
        let dir = std::env::temp_dir().join(format!("frus-swift-plan-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ios")).unwrap();
        std::fs::create_dir_all(dir.join("objc")).unwrap();
        std::fs::write(dir.join("ios").join("Battery.swift"), "").unwrap();
        std::fs::write(dir.join("objc").join("Old.m"), "").unwrap();
        let plugins = [plugin(
            &dir,
            "battery-plugin",
            Apple {
                swift: vec!["ios".into()],
                frameworks: vec!["IOKit".into()],
                handler: Some("BatteryPlugin".into()),
                ..Apple::default()
            },
            Apple {
                objc: vec!["objc".into()],
                frameworks: vec!["IOKit".into(), "AppKit".into()],
                ..Apple::default()
            },
        )];
        let found = sources(&plugins, Platform::Macos).unwrap();
        assert_eq!(found.frameworks, ["IOKit", "AppKit"]);
        assert_eq!(
            found.handlers,
            [("battery-plugin".into(), "BatteryPlugin".into(), true)]
        );
        // iOS takes `apple` alone here: no Objective-C, the same handler.
        let ios = sources(&plugins, Platform::Ios).unwrap();
        assert!(ios.objc.is_empty() && ios.swift.len() == 1);

        let work = Path::new("/w");
        let plan = plan(&found, "aarch64-apple-darwin", &tools(), work).unwrap();
        assert_eq!(plan.commands.len(), 3);
        let swiftc = plan.commands[0].join(" ");
        assert!(swiftc.starts_with("xcrun --sdk macosx swiftc -parse-as-library -emit-library -static -module-name FrusPlugins"), "{swiftc}");
        assert!(
            swiftc.contains("-target arm64-apple-macosx11.0 -sdk /sdk/MacOSX.sdk"),
            "{swiftc}"
        );
        assert!(swiftc.contains("FrusPluginRuntime.swift"), "{swiftc}");
        assert!(swiftc.contains("FrusPluginRegistry.swift"), "{swiftc}");
        assert!(swiftc.contains("Battery.swift"), "{swiftc}");
        let clang = plan.commands[1].join(" ");
        assert!(clang.contains("clang -c -fobjc-arc"), "{clang}");
        assert!(clang.contains("Old.m"), "{clang}");
        let libtool = plan.commands[2].join(" ");
        assert!(libtool.starts_with("xcrun libtool -static -o"), "{libtool}");
        assert!(libtool.contains("objc0.o"), "{libtool}");

        let link = link_args(
            Path::new("/w/libFrusPlugins-1.a"),
            &plan.frameworks,
            &tools(),
        );
        assert_eq!(link[0], "-Wl,-force_load,/w/libFrusPlugins-1.a");
        assert!(link.contains(&"-L/xc/usr/lib/swift/macosx".to_string()));
        let joined = link.join(" ");
        assert!(
            joined.contains("-framework IOKit -framework AppKit"),
            "{joined}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// On a Mac with Xcode's tools (CI's macOS job), the runtime and the template's battery
    /// plugin really compile.
    #[cfg(target_os = "macos")]
    #[test]
    fn on_a_mac_the_runtime_and_the_battery_plugin_compile() {
        if Command::new("xcrun").arg("--version").output().is_err() {
            return;
        }
        let dir = std::env::temp_dir().join(format!("frus-swift-real-{}", std::process::id()));
        let sources_dir = dir.join("macos");
        std::fs::create_dir_all(&sources_dir).unwrap();
        // The handler, and the stub the declaration gives (milestone 864).
        for (name, template) in [
            (
                "BatteryApple.swift",
                include_str!("../../template-plugin/apple/{{ClassName}}Apple.swift"),
            ),
            (
                "BatteryApi.swift",
                include_str!("../../template-plugin/apple/{{ClassName}}Api.swift"),
            ),
        ] {
            std::fs::write(
                sources_dir.join(name),
                template.replace("{{ClassName}}", "Battery"),
            )
            .unwrap();
        }
        let plugins = [plugin(
            &dir,
            "battery-plugin",
            Apple {
                swift: vec!["macos".into()],
                frameworks: vec!["IOKit".into()],
                handler: Some("BatteryApple".into()),
                ..Apple::default()
            },
            Apple::default(),
        )];
        let target = if cfg!(target_arch = "aarch64") {
            "aarch64-apple-darwin"
        } else {
            "x86_64-apple-darwin"
        };
        let link = build(&plugins, Platform::Macos, target, &dir.join("work")).unwrap();
        assert!(link[0].contains("libFrusPlugins-"), "{link:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
