// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The web side of plugins (milestone 863): the scripts their `[package.metadata.frus.plugin.web]`
//! declares, added to the page, and the name of each plugin's handler object, recorded where
//! the connector looks for it (`globalThis.__frusPlugins`).
//!
//! A script is an address (`https://cdn.example/sdk.js`), loaded as it is, or a file of the
//! plugin, served under `frus-plugins/<plugin>/<path>`: copied into the site by `frus build
//! web`, served from the target directory by `frus run -d web`. They are classic scripts at the
//! end of the page's `<head>`, in the order the plugins and their tables give them, so they have
//! run when the application's module starts.

use std::path::{Path, PathBuf};

use super::Plugin;
use crate::project::Project;

/// What the plugins add to the page.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Page {
    /// The tags for the end of `<head>`; empty when no plugin has a web side.
    pub head: String,
    /// The plugins' own files: where each is, and the path the page asks for it under
    /// (`frus-plugins/<plugin>/<path>`).
    pub files: Vec<(PathBuf, String)>,
}

/// The folder a page's plugin files are served under.
pub(crate) const PREFIX: &str = "frus-plugins";

/// What the plugins of `project`'s web build add to its page.
pub(crate) fn page(project: &Project) -> Result<Page, String> {
    let plugins = super::load(project, super::Platform::Web.default_target())?;
    page_of(&plugins)
}

/// What `plugins` add to the page. A script that is neither an address nor a file inside its
/// plugin is an error naming the plugin.
pub(crate) fn page_of(plugins: &[Plugin]) -> Result<Page, String> {
    let mut page = Page::default();
    let mut names = Vec::new();
    for plugin in plugins {
        for script in &plugin.web.scripts {
            if script.starts_with("https://") || script.starts_with("http://") {
                page.head.push_str(&format!(
                    "<script src=\"{}\"></script>\n",
                    crate::permissions::xml_escape(script)
                ));
                continue;
            }
            let (file, url) = own_file(plugin, script, "script")?;
            page.head.push_str(&format!(
                "<script src=\"./{}\"></script>\n",
                crate::permissions::xml_escape(&url)
            ));
            page.files.push((file, url));
        }
        for file in &plugin.web.files {
            page.files.push(own_file(plugin, file, "file")?);
        }
        if let Some(handler) = &plugin.web.handler {
            names.push(format!("{:?}:{:?}", plugin.name, handler));
        }
    }
    if !names.is_empty() {
        // Names are crate names and identifiers (checked when the table is read): nothing in
        // them ends the string or the script.
        page.head.push_str(&format!(
            "<script>globalThis.__frusPlugins=Object.assign(globalThis.__frusPlugins||{{}},{{{}}});</script>\n",
            names.join(",")
        ));
    }
    Ok(page)
}

/// Where `path`, a file `plugin` declares, is, and where the page finds it. `kind` names it in
/// the errors.
fn own_file(plugin: &Plugin, path: &str, kind: &str) -> Result<(PathBuf, String), String> {
    let relative = Path::new(path);
    if relative.is_absolute()
        || relative
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        let or = if kind == "script" {
            "an https:// address or "
        } else {
            ""
        };
        return Err(format!(
            "{} {}: the web {kind} `{path}` must be {or}a path inside the crate",
            plugin.name, plugin.version
        ));
    }
    let file = plugin.root.join(relative);
    if !file.is_file() {
        return Err(format!(
            "{} {} declares the web {kind} {}, which is not there",
            plugin.name,
            plugin.version,
            file.display()
        ));
    }
    let url = format!("{PREFIX}/{}/{}", plugin.name, path.replace('\\', "/"));
    Ok((file, url))
}

/// `html` with `head` at the end of its `<head>` (or at the top when it has none).
pub(crate) fn insert(html: &str, head: &str) -> String {
    if head.is_empty() {
        return html.to_string();
    }
    match html.find("</head>") {
        Some(at) => format!("{}{head}{}", &html[..at], &html[at..]),
        None => format!("{head}{html}"),
    }
}

/// Copies the page's files under `root`, each at its path.
pub(crate) fn place(page: &Page, root: &Path) -> Result<(), String> {
    for (file, url) in &page.files {
        let to = root.join(url);
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::copy(file, &to).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::Web;

    fn plugin(dir: &Path, name: &str, scripts: &[&str], handler: Option<&str>) -> Plugin {
        Plugin {
            name: name.into(),
            version: "0.1.0".into(),
            root: dir.to_path_buf(),
            web: Web {
                scripts: scripts.iter().map(|s| s.to_string()).collect(),
                handler: handler.map(str::to_string),
                ..Web::default()
            },
            ..Plugin::default()
        }
    }

    #[test]
    fn scripts_and_handler_names_reach_the_page() {
        let dir = std::env::temp_dir().join(format!("frus-web-plugins-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("web")).unwrap();
        std::fs::write(
            dir.join("web").join("battery.js"),
            "globalThis.batteryPlugin={}",
        )
        .unwrap();
        let page = page_of(&[
            plugin(
                &dir,
                "battery-plugin",
                &["web/battery.js"],
                Some("batteryPlugin"),
            ),
            plugin(
                &dir,
                "sdk-plugin",
                &["https://cdn.example/sdk.js?a=1&b=2"],
                None,
            ),
        ])
        .unwrap();
        assert!(page
            .head
            .contains("<script src=\"./frus-plugins/battery-plugin/web/battery.js\"></script>"));
        assert!(page
            .head
            .contains("<script src=\"https://cdn.example/sdk.js?a=1&amp;b=2\"></script>"));
        assert!(page.head.contains(
            "globalThis.__frusPlugins=Object.assign(globalThis.__frusPlugins||{},{\"battery-plugin\":\"batteryPlugin\"});"
        ));
        assert_eq!(
            page.files,
            [(
                dir.join("web/battery.js"),
                "frus-plugins/battery-plugin/web/battery.js".to_string()
            )]
        );
        // Placed under a site, at the path the page asks for.
        let site = dir.join("site");
        place(&page, &site).unwrap();
        assert!(site
            .join("frus-plugins/battery-plugin/web/battery.js")
            .is_file());
        // At the end of <head>, before the application's module.
        let html = insert(
            "<html><head><title>x</title></head><body></body>",
            &page.head,
        );
        let end = html.find("</head>").unwrap();
        assert!(html.find("batteryPlugin").unwrap() < end);
        assert_eq!(insert("<p>x</p>", ""), "<p>x</p>");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_script_outside_the_plugin_or_missing_is_refused() {
        let dir = std::env::temp_dir();
        for script in ["../x.js", "/abs/x.js", "missing-863.js"] {
            let error = page_of(&[plugin(&dir, "p", &[script], None)]).unwrap_err();
            assert!(error.contains("p 0.1.0"), "{error}");
        }
        assert_eq!(page_of(&[]).unwrap(), Page::default());
    }

    /// Milestone 1033: a file beside the scripts is served, and the page does not load it.
    #[test]
    fn a_file_is_served_without_a_tag() {
        let dir = std::env::temp_dir().join(format!("frus-web-files-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("web")).unwrap();
        std::fs::write(dir.join("web/worker.js"), "").unwrap();
        let mut with_file = plugin(&dir, "push", &[], None);
        with_file.web.files = vec!["web/worker.js".into()];
        let page = page_of(&[with_file.clone()]).unwrap();
        assert_eq!(page.head, "");
        assert_eq!(
            page.files,
            [(
                dir.join("web/worker.js"),
                "frus-plugins/push/web/worker.js".to_string()
            )]
        );
        for file in ["https://cdn.example/worker.js", "../x.js", "web/none.js"] {
            with_file.web.files = vec![file.into()];
            let error = page_of(&[with_file.clone()]).unwrap_err();
            assert!(
                error.contains("push 0.1.0") && error.contains("web file"),
                "{error}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
