use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

pub struct Component {
    pub name: String,
    directory: PathBuf,
}

impl Component {
    pub(crate) fn scss_path(&self) -> Option<PathBuf> {
        let path = self.directory.join(format!("{}.scss", self.name));
        path.is_file().then_some(path)
    }
}

pub fn discover(root: &Path, allow_empty: bool) -> Result<Vec<Component>, String> {
    let entries =
        fs::read_dir(root).map_err(|error| format!("read {}: {error}", root.display()))?;
    let mut components = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("read entry in {}: {error}", root.display()))?;
        let directory = entry.path();
        if !directory.is_dir() {
            continue;
        }

        let name = file_name(&directory)?;
        if directory.join(format!("{name}.html")).is_file() {
            components.push(Component { name, directory });
        }
    }
    components.sort_by(|left, right| left.name.cmp(&right.name));
    if components.is_empty() && !allow_empty {
        return Err(format!("no components found under {}", root.display()));
    }
    Ok(components)
}

#[cfg(test)]
pub fn compile_template(
    component: &Component,
    manifest: &Path,
) -> Result<(String, String), String> {
    compile_template_with_backend(component, manifest, rangular_aot::Backend::Leptos)
}

pub fn compile_template_with_backend(
    component: &Component,
    manifest: &Path,
    backend: rangular_aot::Backend,
) -> Result<(String, String), String> {
    let html_path = component.directory.join(format!("{}.html", component.name));
    let html = fs::read_to_string(&html_path)
        .map_err(|error| format!("read {}: {error}", html_path.display()))?;
    let source = relative_label(manifest, &html_path);
    let view_name = format!("{}_view", component.name);
    let compiled = if backend == rangular_aot::Backend::Gpui {
        let sheet = match component.scss_path() {
            Some(path) => {
                let scss = fs::read_to_string(&path)
                    .map_err(|error| format!("read {}: {error}", path.display()))?;
                Some(rangular_css::compile_scss_to_gpui(&scss))
            }
            None => None,
        };
        let styles = sheet.as_ref();
        if let Some(sheet) = styles
            && !sheet.ok()
        {
            return Err(format!("{source} styles: {:?}", sheet.issues));
        }
        rangular_aot::compile_named_gpui_with_styles(&html, &source, &view_name, styles)
    } else {
        rangular_aot::compile_named_with_backend(&html, &source, &view_name, backend)
    };
    if !compiled.ok() {
        return Err(format!("{source}: {:?}", compiled.issues));
    }
    Ok((view_name, compiled.code))
}

pub fn relative_label(manifest: &Path, path: &Path) -> String {
    path.strip_prefix(manifest)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn file_name(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(OsStr::to_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("{} has no valid UTF-8 file name", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{
        Component, compile_template, compile_template_with_backend, discover, relative_label,
    };
    use crate::test_support::TempDir;
    use std::fs;

    #[test]
    fn discovers_sorted_template_directories_and_optional_scss() {
        let temp = TempDir::new();
        let root = temp.path().join("components");
        fs::create_dir_all(root.join("zeta")).unwrap();
        fs::write(root.join("zeta/zeta.html"), "<p>Zeta</p>").unwrap();
        fs::write(root.join("zeta/zeta.scss"), ".zeta { color: red; }").unwrap();
        fs::create_dir_all(root.join("alpha")).unwrap();
        fs::write(root.join("alpha/alpha.html"), "<p>Alpha</p>").unwrap();
        fs::create_dir_all(root.join("ignored")).unwrap();
        fs::write(root.join("ignored/other.html"), "<p>Ignored</p>").unwrap();
        fs::write(root.join("file.txt"), "ignored").unwrap();

        let components = discover(&root, false).unwrap();
        assert_eq!(
            components
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>(),
            ["alpha", "zeta"]
        );
        assert_eq!(components[0].scss_path(), None);
        assert_eq!(components[1].scss_path(), Some(root.join("zeta/zeta.scss")));
    }

    #[test]
    fn reports_missing_and_empty_component_roots() {
        let temp = TempDir::new();
        assert!(matches!(
            discover(&temp.path().join("absent"), true),
            Err(error) if error.contains("read ")
        ));
        let empty = temp.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(
            matches!(discover(&empty, false), Err(error) if error.contains("no components found"))
        );
        assert!(discover(&empty, true).unwrap().is_empty());
    }

    #[test]
    fn compiles_template_and_reports_read_or_template_errors() {
        let temp = TempDir::new();
        let component_dir = temp.path().join("components/card");
        fs::create_dir_all(&component_dir).unwrap();
        let component = Component {
            name: "card".into(),
            directory: component_dir.clone(),
        };
        fs::write(component_dir.join("card.html"), "<p>Hello</p>").unwrap();
        let (name, code) = compile_template(&component, temp.path()).unwrap();
        assert_eq!(name, "card_view");
        assert_ne!(code, "");

        fs::write(component_dir.join("card.html"), "{{ broken").unwrap();
        assert!(
            compile_template(&component, temp.path())
                .unwrap_err()
                .contains("card.html")
        );
        fs::remove_file(component_dir.join("card.html")).unwrap();
        assert!(
            compile_template(&component, temp.path())
                .unwrap_err()
                .contains("read ")
        );
    }

    #[test]
    fn compiles_gpui_template_with_scss_and_rejects_bad_styles() {
        let temp = TempDir::new();
        let component_dir = temp.path().join("components/panel");
        fs::create_dir_all(&component_dir).unwrap();
        let component = Component {
            name: "panel".into(),
            directory: component_dir.clone(),
        };
        fs::write(
            component_dir.join("panel.html"),
            "<button type=\"button\">Go</button>",
        )
        .unwrap();
        fs::write(
            component_dir.join("panel.scss"),
            ":host { padding: 8px; } button { color: #ffffff; }",
        )
        .unwrap();
        let (name, code) =
            compile_template_with_backend(&component, temp.path(), rangular_aot::Backend::Gpui)
                .unwrap();
        assert_eq!(name, "panel_view");
        assert!(
            code.contains("rangular::gpui::kit::button::Button::new"),
            "{code}"
        );
        assert!(code.contains(".label"), "{code}");
        assert!(code.contains("rgb") || code.contains("px"), "{code}");

        fs::write(
            component_dir.join("panel.scss"),
            "div { filter: blur(1px); }",
        )
        .unwrap();
        let err =
            compile_template_with_backend(&component, temp.path(), rangular_aot::Backend::Gpui)
                .unwrap_err();
        assert!(err.contains("styles") || err.contains("RANG"), "{err}");

        fs::remove_file(component_dir.join("panel.scss")).unwrap();
        let (name, code) =
            compile_template_with_backend(&component, temp.path(), rangular_aot::Backend::Gpui)
                .unwrap();
        assert_eq!(name, "panel_view");
        assert!(
            code.contains("rangular::gpui::kit::button::Button::new"),
            "{code}"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let scss = component_dir.join("panel.scss");
            fs::write(&scss, ":host { padding: 1px; }").unwrap();
            let mut perms = fs::metadata(&scss).unwrap().permissions();
            perms.set_mode(0o000);
            fs::set_permissions(&scss, perms).unwrap();
            let err =
                compile_template_with_backend(&component, temp.path(), rangular_aot::Backend::Gpui)
                    .unwrap_err();
            assert!(err.contains("read "), "{err}");
            let mut perms = fs::metadata(&scss).unwrap().permissions();
            perms.set_mode(0o644);
            fs::set_permissions(&scss, perms).unwrap();
        }
    }

    #[test]
    fn relative_labels_handle_inside_and_outside_paths() {
        let temp = TempDir::new();
        assert_eq!(
            relative_label(temp.path(), &temp.path().join("src/a.html")),
            "src/a.html"
        );
        assert!(
            relative_label(temp.path(), std::path::Path::new("/outside/a.html"))
                .contains("outside/a.html")
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_component_directory_names_that_are_not_utf8() {
        use std::os::unix::ffi::OsStrExt;

        let temp = TempDir::new();
        let root = temp.path().join("components");
        fs::create_dir_all(&root).unwrap();
        let invalid_name = std::ffi::OsStr::from_bytes(b"bad-\xff");
        fs::create_dir(root.join(invalid_name)).unwrap();
        assert!(matches!(discover(&root, false), Err(error) if error.contains("valid UTF-8")));
    }
}
