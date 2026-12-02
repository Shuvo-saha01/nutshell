//! The command list on the application window's home view: suggestions,
//! settings pages, individual settings, format families and commands,
//! filtered by what is typed in the search field.
//!
//! Pure: everything it shows comes in through [`Ctx`], so it is easy to test
//! and to render in the snapshots.

use nutshell_core::settings::{Settings, Theme as ThemePref};
use slint::SharedString;

use crate::{HistoryRow, PaletteItem};

/// The row at the very top of the home view, when something needs attention.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Banner {
    None,
    /// A newer version can be downloaded.
    Update { latest: String, current: String },
    /// A newer version is installed; a restart is missing.
    Restart { installed: String },
    /// The global shortcut isn't registered.
    Shortcut,
}

/// A family of formats ("Documents", "Images", …) counted from the registry.
#[derive(Debug, Clone)]
pub struct Family {
    pub name: &'static str,
    pub icon: &'static str,
    pub routes: usize,
    pub examples: String,
}

pub struct Ctx<'a> {
    pub version: &'a str,
    pub shortcut: &'a str,
    pub banner: Banner,
    /// Latest conversions, shown as suggestions when nothing is typed.
    pub recent: &'a [HistoryRow],
    /// Conversions matching the query.
    pub found: &'a [HistoryRow],
    pub history_total: u32,
    /// (installed, total) conversion engines.
    pub tools: (usize, usize),
    pub settings: &'a Settings,
    pub output_folder: &'a str,
    pub families: &'a [Family],
    pub repository: &'a str,
    pub author_url: &'a str,
}

#[derive(Default)]
struct Entry {
    action: &'static str,
    arg: String,
    title: String,
    subtitle: String,
    kind: String,
    icon: &'static str,
    tone: &'static str,
    keywords: &'static str,
}

impl Entry {
    fn new(action: &'static str, arg: impl Into<String>, icon: &'static str, title: impl Into<String>) -> Self {
        Entry { action, arg: arg.into(), icon, title: title.into(), ..Default::default() }
    }
    fn sub(mut self, s: impl Into<String>) -> Self {
        self.subtitle = s.into();
        self
    }
    fn kind(mut self, s: impl Into<String>) -> Self {
        self.kind = s.into();
        self
    }
    fn keys(mut self, k: &'static str) -> Self {
        self.keywords = k;
        self
    }
    fn tone(mut self, t: &'static str) -> Self {
        self.tone = t;
        self
    }
    fn matches(&self, terms: &[String]) -> bool {
        let hay = format!("{} {} {} {}", self.title, self.subtitle, self.kind, self.keywords).to_lowercase();
        terms.iter().all(|t| hay.contains(t.as_str()))
    }
}

fn on_off(b: bool) -> &'static str {
    if b {
        "On"
    } else {
        "Off"
    }
}

fn plural(n: u32, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

fn conversion(h: &HistoryRow) -> Entry {
    let (icon, tone) = if h.ok {
        ("ok", "ok")
    } else if h.cancelled {
        ("cancel", "")
    } else {
        ("fail", "error")
    };
    let (action, arg) = if h.has_output { ("open", h.output.to_string()) } else { ("page", "history".to_string()) };
    let route = h.route.split(" · ").next().unwrap_or_default().to_string();
    Entry::new(action, arg, icon, h.name.as_str())
        .sub(if h.ok || h.cancelled { route } else { format!("{route} · {}", h.detail) })
        .kind(h.when.as_str())
        .tone(tone)
}

fn pages(c: &Ctx) -> Vec<Entry> {
    vec![
        Entry::new("page", "history", "history", "History")
            .sub(if c.history_total == 0 { "No conversions yet".into() } else { plural(c.history_total, "conversion", "conversions") })
            .kind("Workspace")
            .keys("recent past conversions log"),
        Entry::new("page", "general", "general", "General")
            .sub("Startup, appearance and output folder")
            .kind("Preferences")
            .keys("settings preferences"),
        Entry::new("page", "shortcut", "shortcut", "Keyboard Shortcuts")
            .sub(c.shortcut)
            .kind("Preferences")
            .keys("hotkey keybinding settings"),
        Entry::new("page", "conversion", "conversion", "Conversion")
            .sub("Quality, PDF and history")
            .kind("Preferences")
            .keys("defaults settings"),
        Entry::new("page", "dependencies", "integrations", "Integrations")
            .sub(format!("{} of {} engines ready · file manager", c.tools.0, c.tools.1))
            .kind("Preferences")
            .keys("dependencies tools libreoffice poppler ffmpeg nautilus"),
        Entry::new("page", "about", "about", "About & Updates")
            .sub(format!("Version {}", c.version))
            .kind("Application")
            .keys("version license update"),
    ]
}

/// Individual settings: searchable, each opens the page it is on.
fn settings(c: &Ctx) -> Vec<Entry> {
    let st = c.settings;
    let theme = match st.theme {
        ThemePref::System => "System",
        ThemePref::Light => "Light",
        ThemePref::Dark => "Dark",
    };
    let output = if st.output_dir.is_some() && !c.output_folder.is_empty() { c.output_folder } else { "Next to original" };
    let set = |page: &'static str, page_name: &str, title: &str, value: String, keys: &'static str| {
        Entry::new("page", page, "setting", title).sub(page_name).kind(value).keys(keys)
    };
    vec![
        set("general", "General", "Launch at login", on_off(st.launch_on_startup).into(), "autostart startup boot"),
        set("general", "General", "Keep running in the background", on_off(st.keep_running).into(), "tray close quit"),
        set("general", "General", "Notifications", on_off(st.notifications).into(), "notify alert"),
        set("general", "General", "Appearance", theme.into(), "theme dark light mode colour color"),
        set("general", "General", "Save converted files", output.into(), "output folder directory location beside"),
        set("general", "General", "Remember last format", on_off(st.remember_last_format).into(), "recent format"),
        set("shortcut", "Keyboard Shortcuts", "Change shortcut", c.shortcut.into(), "keyboard hotkey record key binding"),
        Entry::new("reset-shortcut", "", "refresh", "Reset shortcut to default")
            .sub("Keyboard Shortcuts")
            .kind("Command")
            .keys("keyboard hotkey restore"),
        set("conversion", "Conversion", "Image quality", format!("{}%", st.image_quality), "jpg jpeg webp compression"),
        set("conversion", "Conversion", "PDF page size", st.pdf_page_size.to_uppercase(), "a4 letter legal paper"),
        set("conversion", "Conversion", "PDF to image resolution", format!("{} dpi", st.raster_dpi), "dpi raster render"),
        set(
            "conversion",
            "Conversion",
            "If the output file already exists",
            if st.collision == nutshell_core::conversion::output::Collision::Overwrite { "Replace" } else { "Keep both" }.into(),
            "overwrite replace keep both collision duplicate",
        ),
        set("conversion", "Conversion", "Keep conversion history", on_off(st.history_enabled).into(), "history log"),
        set("conversion", "Conversion", "Remember up to", format!("{} entries", st.history_limit), "history limit retention"),
        set(
            "dependencies",
            "Integrations",
            "Conversion engines",
            format!("{} of {} installed", c.tools.0, c.tools.1),
            "libreoffice poppler ffmpeg tools dependencies install missing",
        ),
        set("dependencies", "Integrations", "File manager integration", String::new(), "nautilus files explorer context menu right-click"),
        set("about", "About & Updates", "Check for updates automatically", on_off(st.check_updates).into(), "auto update"),
    ]
}

fn families(c: &Ctx) -> Vec<Entry> {
    c.families
        .iter()
        .map(|f| {
            Entry::new("convert", "", f.icon, f.name)
                .sub(f.examples.as_str())
                .kind(format!("{} conversions", f.routes))
                .keys("format formats convert")
        })
        .collect()
}

fn commands(c: &Ctx) -> Vec<Entry> {
    vec![
        Entry::new("update", "", "refresh", "Check for Updates").kind("Command").keys("update upgrade new version"),
        Entry::new("restart", "", "refresh", "Restart Nutshell").kind("Command").keys("reload relaunch"),
        Entry::new("url", c.repository, "code", "Source Code").sub("GitHub").kind("Link").keys("github repository"),
        Entry::new("url", format!("{}/issues", c.repository), "bug", "Report a Problem").sub("GitHub issues").kind("Link").keys("bug issue feedback help"),
        Entry::new("url", c.author_url, "user", "Author's Portfolio").sub("raunaksahahere").kind("Link").keys("author website"),
        Entry::new("quit", "", "quit", "Quit Nutshell").kind("Command").keys("exit close stop"),
    ]
}

fn banner(c: &Ctx) -> Option<Entry> {
    match &c.banner {
        Banner::None => None,
        Banner::Update { latest, current } => Some(
            Entry::new("update", "", "download", format!("Nutshell {latest} is available"))
                .sub(format!("You have {current}"))
                .kind("Update")
                .tone("accent"),
        ),
        Banner::Restart { installed } => Some(
            Entry::new("restart", "", "refresh", "Restart to finish updating")
                .sub(format!("Nutshell {installed} is installed"))
                .kind("Restart")
                .tone("accent"),
        ),
        Banner::Shortcut => Some(
            Entry::new("page", "shortcut", "shortcut", "Set up your shortcut")
                .sub("It isn't registered yet")
                .kind("Shortcut")
                .tone("warn"),
        ),
    }
}

/// The rows to show for `query` ("" for the home view), in sections.
pub fn items(c: &Ctx, query: &str) -> Vec<PaletteItem> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut sections: Vec<(&str, Vec<Entry>)> = vec![];
    let convert = Entry::new("convert", "", "convert", "Convert Files…")
        .sub("Choose files to convert")
        .kind("Command")
        .keys("open choose pick add new");

    if terms.is_empty() {
        if let Some(b) = banner(c) {
            sections.push(("", vec![b]));
        }
        let mut suggestions = vec![convert];
        suggestions.extend(c.recent.iter().take(4).map(conversion));
        sections.push(("Suggestions", suggestions));
        sections.push(("Settings", pages(c)));
        sections.push(("Formats", families(c)));
        sections.push(("Commands", commands(c)));
    } else {
        let keep = |v: Vec<Entry>| v.into_iter().filter(|e| e.matches(&terms)).collect::<Vec<_>>();
        sections.push(("Suggestions", keep(vec![convert])));
        // the history search already matched these
        sections.push(("Conversions", c.found.iter().take(6).map(conversion).collect()));
        let mut s = keep(pages(c));
        s.extend(keep(settings(c)));
        sections.push(("Settings", s));
        sections.push(("Formats", keep(families(c))));
        sections.push(("Commands", keep(commands(c))));
    }

    let mut out = vec![];
    let mut headers = 0;
    for (title, entries) in sections {
        for (i, e) in entries.into_iter().enumerate() {
            let header = if i == 0 && !title.is_empty() { title } else { "" };
            if !header.is_empty() {
                headers += 1;
            }
            out.push(PaletteItem {
                action: s(e.action),
                arg: s(e.arg),
                title: s(e.title),
                subtitle: s(e.subtitle),
                kind: s(e.kind),
                icon: s(e.icon),
                tone: s(e.tone),
                header: s(header),
                headers,
            });
        }
    }
    out
}

fn s(v: impl Into<SharedString>) -> SharedString {
    v.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx<'a>(st: &'a Settings, recent: &'a [HistoryRow], found: &'a [HistoryRow], fam: &'a [Family]) -> Ctx<'a> {
        Ctx {
            version: "2.2.0",
            shortcut: "Super+Shift+C",
            banner: Banner::None,
            recent,
            found,
            history_total: recent.len() as u32,
            tools: (2, 3),
            settings: st,
            output_folder: "",
            families: fam,
            repository: "https://example.invalid/nutshell",
            author_url: "https://example.invalid",
        }
    }

    fn row(name: &str, ok: bool) -> HistoryRow {
        HistoryRow {
            name: name.into(),
            route: "PDF → PNG · out.png".into(),
            ok,
            has_output: ok,
            output: if ok { "/tmp/out.png".into() } else { "".into() },
            detail: if ok { "".into() } else { "damaged".into() },
            when: "2 min ago".into(),
            ..Default::default()
        }
    }

    fn titles(items: &[PaletteItem]) -> Vec<String> {
        items.iter().map(|i| i.title.to_string()).collect()
    }

    #[test]
    fn home_has_sections_in_order() {
        let st = Settings::default();
        let recent = [row("a.pdf", true), row("b.pdf", false)];
        let fam = [Family { name: "Documents", icon: "document", routes: 10, examples: "PDF · DOCX".into() }];
        let items = items(&ctx(&st, &recent, &[], &fam), "");
        let headers: Vec<_> = items.iter().filter(|i| !i.header.is_empty()).map(|i| i.header.to_string()).collect();
        assert_eq!(headers, ["Suggestions", "Settings", "Formats", "Commands"]);
        assert_eq!(items[0].title, "Convert Files…");
        assert_eq!(items[1].action, "open");
        assert_eq!(items[1].arg, "/tmp/out.png");
        assert_eq!(items[1].subtitle, "PDF → PNG", "output name is dropped from the route");
        assert_eq!(items[2].action, "page", "a failed conversion opens History");
        assert_eq!(items[2].tone, "error");
        assert_eq!(items.last().unwrap().headers, 4);
        // individual settings only show up when searching
        assert!(!titles(&items).contains(&"Image quality".to_string()));
    }

    #[test]
    fn banner_comes_first_without_a_header() {
        let st = Settings::default();
        let mut c = ctx(&st, &[], &[], &[]);
        c.banner = Banner::Update { latest: "2.3.0".into(), current: "2.2.0".into() };
        let items = items(&c, "");
        assert_eq!(items[0].title, "Nutshell 2.3.0 is available");
        assert_eq!(items[0].header, "");
        assert_eq!(items[0].headers, 0);
        assert_eq!(items[1].header, "Suggestions");
    }

    #[test]
    fn search_finds_settings_by_keyword_and_all_terms() {
        let st = Settings::default();
        let found = [row("report.pdf", true)];
        let c = ctx(&st, &[], &found, &[]);
        let t = titles(&items(&c, "webp"));
        assert_eq!(t, ["report.pdf", "Image quality"]);
        let t = titles(&items(&c, "DARK"));
        assert!(t.contains(&"Appearance".to_string()), "{t:?}");
        let t = titles(&items(&c, "pdf size"));
        assert!(t.contains(&"PDF page size".to_string()) && !t.contains(&"PDF to image resolution".to_string()), "{t:?}");
        assert_eq!(items(&ctx(&st, &[], &[], &[]), "zzzz-nothing").len(), 0);
    }

    #[test]
    fn headers_count_only_non_empty_sections() {
        let st = Settings::default();
        let c = ctx(&st, &[], &[], &[]);
        let items = items(&c, "quit");
        // a setting mentions quitting too, so two sections
        assert_eq!(titles(&items), ["Keep running in the background", "Quit Nutshell"]);
        assert_eq!((items[0].header.as_str(), items[0].headers), ("Settings", 1));
        assert_eq!((items[1].header.as_str(), items[1].headers), ("Commands", 2));
    }
}
