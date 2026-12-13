//! Compile-time embedded panel sources for the code rail (Leptos demo paths).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowcaseLang {
    Html,
    Scss,
    Rust,
}

impl ShowcaseLang {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Html => "Template",
            Self::Scss => "SCSS",
            Self::Rust => "Host",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ShowcaseFile {
    pub name: &'static str,
    pub source: &'static str,
    pub lang: ShowcaseLang,
}

#[derive(Clone, Copy, Debug)]
pub struct ShowcaseEntry {
    pub panel_id: &'static str,
    pub files: &'static [ShowcaseFile],
}

macro_rules! panel_triple {
    ($dir:literal) => {
        [
            file(
                concat!($dir, ".html"),
                include_str!(concat!(
                    "../../../demo-leptos/src/components/",
                    $dir,
                    "/",
                    $dir,
                    ".html"
                )),
                ShowcaseLang::Html,
            ),
            file(
                concat!($dir, ".scss"),
                include_str!(concat!(
                    "../../../demo-leptos/src/components/",
                    $dir,
                    "/",
                    $dir,
                    ".scss"
                )),
                ShowcaseLang::Scss,
            ),
            file(
                concat!($dir, ".rs"),
                include_str!(concat!(
                    "../../../demo-leptos/src/components/",
                    $dir,
                    "/",
                    $dir,
                    ".rs"
                )),
                ShowcaseLang::Rust,
            ),
        ]
    };
}

pub const SHOWCASE: &[ShowcaseEntry] = &[
    entry("chrome-header", &panel_triple!("chrome_header")),
    entry("color-field", &panel_triple!("color_field")),
    entry("asset-icon", &panel_triple!("asset_icon")),
    entry("layout-shell", &panel_triple!("layout_shell")),
    entry("named-slots", &panel_triple!("named_slots")),
    entry(
        "io-parent",
        &[
            panel_triple!("io_parent")[0],
            panel_triple!("io_parent")[1],
            panel_triple!("io_parent")[2],
            panel_triple!("io_child")[0],
            panel_triple!("io_child")[1],
            panel_triple!("io_child")[2],
        ],
    ),
    entry("pipes", &panel_triple!("pipes")),
    entry("two-way", &panel_triple!("two_way")),
    entry("field-required", &panel_triple!("field_required")),
    entry("field-validators", &panel_triple!("field_validators")),
    entry("event-payload", &panel_triple!("event_payload")),
    entry("template-outlet", &panel_triple!("template_outlet")),
    entry("item-list", &panel_triple!("item_list")),
];

const fn entry(panel_id: &'static str, files: &'static [ShowcaseFile]) -> ShowcaseEntry {
    ShowcaseEntry { panel_id, files }
}

const fn file(name: &'static str, source: &'static str, lang: ShowcaseLang) -> ShowcaseFile {
    ShowcaseFile { name, source, lang }
}

pub fn entry_for(panel_id: &str) -> Option<&'static ShowcaseEntry> {
    SHOWCASE.iter().find(|e| e.panel_id == panel_id)
}

pub fn default_file_index(panel_id: &str) -> usize {
    if panel_id == "io-parent" {
        3
    } else {
        0
    }
}

pub fn source_for(
    panel_id: &str,
    file_index: usize,
) -> Option<(&'static [ShowcaseFile], &'static ShowcaseFile)> {
    let entry = entry_for(panel_id)?;
    let file = entry.files.get(file_index).unwrap_or(&entry.files[0]);
    Some((entry.files, file))
}

pub fn file_stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

pub fn file_extension(name: &str) -> &str {
    name.rsplit_once('.').map_or("", |(_, ext)| ext)
}
