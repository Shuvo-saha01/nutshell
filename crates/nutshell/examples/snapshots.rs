//! Render the UI offscreen to PNGs (no compositor needed):
//!   cargo run -p nutshell --example snapshots -- <out-dir>
//! Uses Slint's software renderer with a fake platform, sample data and
//! both themes. Useful for reviewing layout changes and in CI.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use nutshell_app::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

struct Fake {
    windows: RefCell<Vec<Rc<MinimalSoftwareWindow>>>,
    start: std::time::Instant,
}

impl Platform for Fake {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        let w = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        self.windows.borrow_mut().push(w.clone());
        Ok(w)
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

fn s(x: &str) -> SharedString {
    x.into()
}

fn render(win: &slint::Window, adapter: &MinimalSoftwareWindow, w: u32, h: u32, bg: [u8; 3], path: &str) {
    win.set_size(slint::PhysicalSize::new(w, h));
    let mut buf = vec![PremultipliedRgbaColor::default(); (w * h) as usize];
    // Animations advance on draws: render frames until they settle.
    for _ in 0..40 {
        slint::platform::update_timers_and_animations();
        adapter.request_redraw();
        buf.fill(PremultipliedRgbaColor::default());
        adapter.draw_if_needed(|r| {
            r.render(&mut buf, w as usize);
        });
        std::thread::sleep(Duration::from_millis(15));
    }
    let mut img = image::RgbaImage::new(w, h);
    for (i, p) in buf.iter().enumerate() {
        // composite over the wallpaper colour (buffer is premultiplied)
        let a = p.alpha as u32;
        let px = |c: u8, b: u8| (c as u32 + b as u32 * (255 - a) / 255).min(255) as u8;
        img.put_pixel(i as u32 % w, i as u32 / w, image::Rgba([px(p.red, bg[0]), px(p.green, bg[1]), px(p.blue, bg[2]), 255]));
    }
    img.save(path).unwrap();
    println!("wrote {path}");
}

fn warm(win: &slint::Window, adapter: &MinimalSoftwareWindow) {
    win.set_size(slint::PhysicalSize::new(600, 600));
    let mut buf = vec![PremultipliedRgbaColor::default(); 600 * 600];
    for _ in 0..2 {
        slint::platform::update_timers_and_animations();
        adapter.request_redraw();
        adapter.draw_if_needed(|r| {
            r.render(&mut buf, 600);
        });
    }
}

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "snapshots".into());
    std::fs::create_dir_all(&out).unwrap();
    let fake = Rc::new(Fake { windows: RefCell::new(vec![]), start: std::time::Instant::now() });
    struct P(Rc<Fake>);
    impl Platform for P {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            self.0.create_window_adapter()
        }
        fn duration_since_start(&self) -> Duration {
            self.0.duration_since_start()
        }
    }
    slint::platform::set_platform(Box::new(P(fake.clone()))).unwrap();

    // Wallpapers to check the floating cards against.
    let walls: [(&str, [u8; 3]); 3] = [("white", [255, 255, 255]), ("blue", [58, 96, 140]), ("night", [24, 26, 30])];

    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let bg = if dark { [40, 44, 52] } else { [214, 218, 224] };

        let popup = PopupWindow::new().unwrap();
        let adapter = fake.windows.borrow().last().unwrap().clone();
        popup.global::<Theme>().set_dark(dark);
        popup.set_appear(true);
        popup.set_active(true);
        let cs = popup.global::<ConvertState>();
        cs.set_files(ModelRc::new(VecModel::from(vec![FileItem {
            name: s("Quarterly report.pdf"),
            path: s("/home/me/Documents/Quarterly report.pdf"),
            format: s("PDF"),
            category: s("document"),
            size: s("2.4 MB"),
            folder: s("~/Documents"),
        }])));
        cs.set_files_title(s("Quarterly report.pdf"));
        cs.set_files_subtitle(s("PDF Document · 2.4 MB · ~/Documents"));
        cs.set_center_title(s("Quarte…port.pdf"));
        cs.set_center_detail(s("PDF · 2.4 MB"));
        let icon = nutshell_platform::file_icon::file_icon(std::path::Path::new("/x.pdf"), "application/pdf", 44);
        if let Some(nutshell_platform::file_icon::FileIcon::Path(p)) = icon {
            if let Ok(img) = slint::Image::load_from_path(&p) {
                cs.set_file_icon(img);
                cs.set_has_file_icon(true);
            }
        }
        let cards = |labels: &[&str]| {
            ModelRc::new(VecModel::from(
                labels
                    .iter()
                    .map(|l| Chip {
                        id: s(&l.to_lowercase()),
                        label: s(l),
                        expands: matches!(*l, "Resize" | "Compress"),
                        note: s(match *l {
                            "DOCX" => "Complex layouts may not convert exactly; text and images are kept.",
                            "PNG" | "JPG" => "Each page becomes a separate image.",
                            _ => "",
                        }),
                    })
                    .collect::<Vec<_>>(),
            ))
        };
        let rows = vec![
            FormatRow { header: true, label: s("DOCUMENTS"), ..Default::default() },
            FormatRow { id: s("odt"), label: s("ODT"), description: s("OpenDocument Text"), available: false, reason: s("Needs LibreOffice"), category: s("document"), ..Default::default() },
            FormatRow { id: s("txt"), label: s("TXT"), description: s("Plain Text"), available: true, category: s("document"), ..Default::default() },
            FormatRow { id: s("html"), label: s("HTML"), description: s("Web Page"), available: true, category: s("document"), ..Default::default() },
            FormatRow { header: true, label: s("IMAGES"), ..Default::default() },
            FormatRow { id: s("webp"), label: s("WebP"), description: s("WebP Image"), available: true, multi: true, category: s("image"), ..Default::default() },
            FormatRow { id: s("tiff"), label: s("TIFF"), description: s("TIFF Image"), available: true, multi: true, category: s("image"), ..Default::default() },
        ];
        cs.set_rows(ModelRc::new(VecModel::from(rows)));
        cs.set_output_hint(s("Pages are saved in a new folder next to the original"));
        popup.show().unwrap();
        let shot = |name: &str, bg: [u8; 3]| {
            // Conditional elements are created on the first render; size
            // the window from the state they produce.
            warm(popup.window(), &adapter);
            let w = popup.get_window_width().round() as u32;
            let h = popup.get_window_height().round() as u32;
            render(popup.window(), &adapter, w, h, bg, &format!("{out}/{name}-{theme}.png"));
        };

        // the ring: three cards, the file icon in the middle
        cs.set_phase(s("menu"));
        cs.set_cards(cards(&["DOCX", "PNG", "JPG"]));
        cs.set_more_count(9);
        cs.set_focus_slot(0);
        shot("ring", bg);
        for (wall, color) in walls {
            shot(&format!("ring-on-{wall}"), color);
        }
        // keyboard focus on "More formats", dropdown open with a search
        cs.set_focus_slot(3);
        cs.set_picker_open(true);
        cs.set_active_index(2);
        shot("ring-more", bg);
        cs.set_search(s("t"));
        shot("ring-search", bg);
        cs.set_search(s(""));
        cs.set_picker_open(false);
        // the size petal (right) and its list
        cs.set_cards(cards(&["DOCX", "JPG", "Compress"]));
        cs.set_size_title(s("MAKE THE PDF SMALLER"));
        let size_rows = |rows: &[(&str, &str)]| {
            ModelRc::new(VecModel::from(
                rows.iter().map(|(l, n)| Chip { id: s(l), label: s(l), note: s(n), expands: false }).collect::<Vec<_>>(),
            ))
        };
        cs.set_size_rows(size_rows(&[
            ("Light", "Pictures at 300 dpi, for printing"),
            ("Balanced", "150 dpi, for reading on screen"),
            ("Strong", "96 dpi, the smallest file"),
        ]));
        cs.set_focus_slot(2);
        shot("ring-size", bg);
        cs.set_size_open(true);
        cs.set_size_active(1);
        shot("ring-size-open", bg);
        cs.set_cards(cards(&["PNG", "WebP", "Resize"]));
        cs.set_size_title(s("IMAGE SIZE"));
        cs.set_size_rows(size_rows(&[
            ("75%", "3024 × 2268"),
            ("50%", "2016 × 1512"),
            ("25%", "1008 × 756"),
            ("1920 px", "1920 × 1440"),
            ("1280 px", "1280 × 960"),
            ("Smaller file", "Same size, lower quality"),
        ]));
        cs.set_size_active(0);
        shot("ring-size-image", bg);
        cs.set_size_open(false);
        // tools in the dropdown
        cs.set_rows(ModelRc::new(VecModel::from(vec![
            FormatRow { header: true, label: s("TOOLS"), ..Default::default() },
            FormatRow { id: s("extract"), label: s("Extract"), description: s("Chosen pages as a new PDF"), available: true, ..Default::default() },
            FormatRow { id: s("split"), label: s("Split"), description: s("One PDF per page"), available: true, ..Default::default() },
            FormatRow { id: s("rotate"), label: s("Rotate"), description: s("Turn pages"), available: true, ..Default::default() },
            FormatRow { header: true, label: s("DOCUMENTS"), ..Default::default() },
            FormatRow { id: s("txt"), label: s("TXT"), description: s("Plain Text"), available: true, category: s("document"), ..Default::default() },
        ])));
        cs.set_cards(cards(&["DOCX", "JPG", "Compress"]));
        cs.set_focus_slot(3);
        cs.set_picker_open(true);
        cs.set_active_index(1);
        shot("ring-tools", bg);
        cs.set_picker_open(false);
        // fewer targets
        cs.set_cards(cards(&["PNG", "JPG"]));
        cs.set_more_count(0);
        cs.set_focus_slot(1);
        shot("ring-two", bg);
        cs.set_cards(cards(&["MP3"]));
        cs.set_focus_slot(0);
        shot("ring-one", bg);
        // multi-file selection without a theme icon, with a warning
        cs.set_has_file_icon(false);
        cs.set_files(ModelRc::new(VecModel::from(["PNG", "JPG", "WEBP"].iter().map(|f| FileItem { format: s(f), ..Default::default() }).collect::<Vec<_>>())));
        cs.set_center_title(s("3 files"));
        cs.set_center_detail(s("JPG, PNG, WEBP"));
        cs.set_cards(cards(&["PDF", "PNG", "WebP"]));
        cs.set_more_count(4);
        cs.set_warning(s("Skipping “notes.txt”: not an image"));
        shot("ring-multi", bg);
        cs.set_warning(s(""));
        // anchored on the file manager's own icon (middle left open)
        cs.set_anchored(true);
        cs.set_anchor_width(76.0);
        cs.set_anchor_height(86.0);
        cs.set_cards(cards(&["DOCX", "PNG", "JPG"]));
        cs.set_more_count(9);
        cs.set_focus_slot(0);
        shot("ring-anchored", bg);
        cs.set_anchored(false);
        // no conversions
        cs.set_cards(cards(&[]));
        cs.set_more_count(0);
        cs.set_no_targets(s("Nutshell has no conversions for this format yet."));
        shot("ring-none", bg);
        cs.set_no_targets(s(""));
        cs.set_files(ModelRc::new(VecModel::from(vec![FileItem { format: s("PDF"), ..Default::default() }])));

        // options for the chosen format
        cs.set_selected_id(s("png"));
        cs.set_selected_label(s("PNG"));
        cs.set_show_pages(true);
        cs.set_page_placeholder(s("All 12 pages"));
        cs.set_show_dpi(true);
        cs.set_dpi(s("150"));
        cs.set_note(s("Each page becomes its own image."));
        cs.set_convert_label(s("Convert to PNG"));
        cs.set_selected_title(s("Convert to PNG"));
        cs.set_can_convert(true);
        cs.set_phase(s("ready"));
        shot("popup-options", bg);
        // operations' options
        cs.set_show_pages(false);
        cs.set_show_dpi(false);
        cs.set_selected_title(s("Compress MP4"));
        cs.set_show_video_size(true);
        cs.set_show_level(true);
        cs.set_show_target(true);
        cs.set_note(s("The video is encoded again at a lower bit rate, and scaled down if you choose a smaller size."));
        cs.set_convert_label(s("Compress"));
        shot("popup-options-compress", bg);
        cs.set_target_size(s("2.5"));
        shot("popup-options-target", bg);
        cs.set_target_size(s(""));
        cs.set_show_target(false);
        cs.set_show_video_size(false);
        cs.set_show_level(false);
        cs.set_selected_title(s("Rotate PDF"));
        cs.set_show_angle(true);
        cs.set_show_pages(true);
        cs.set_note(s(""));
        cs.set_convert_label(s("Rotate"));
        shot("popup-options-rotate", bg);
        cs.set_show_angle(false);
        cs.set_selected_title(s("Resize 4 files"));
        cs.set_show_pages(false);
        cs.set_show_scale(true);
        cs.set_note(s("Images are only made smaller, never larger."));
        cs.set_convert_label(s("Resize 4 files"));
        shot("popup-options-resize", bg);
        cs.set_show_scale(false);
        cs.set_selected_title(s("Convert to PNG"));
        cs.set_show_pages(true);
        cs.set_show_dpi(true);
        cs.set_show_pages(false);
        cs.set_show_dpi(false);
        cs.set_note(s(""));
        cs.set_selected_label(s("PDF"));
        cs.set_selected_title(s("Convert to PDF"));
        cs.set_show_layout(true);
        cs.set_show_combine(true);
        cs.set_convert_label(s("Combine 3 into PDF"));
        cs.set_conflict(s("Will replace the existing “Photos.pdf”"));
        shot("popup-options-layout", bg);
        cs.set_show_layout(false);
        cs.set_show_combine(false);
        cs.set_conflict(s(""));

        cs.set_running_title(s("Converting Quarterly report.pdf to PNG"));
        cs.set_stage(s("Rendering page 5 of 12"));
        cs.set_progress(0.42);
        cs.set_progress_known(true);
        cs.set_phase(s("running"));
        shot("popup-running", bg);

        cs.set_all_ok(true);
        cs.set_can_open(true);
        cs.set_result_title(s("Converted to PNG"));
        cs.set_result_subtitle(s("12 files in “Quarterly report PNG”"));
        cs.set_phase(s("done"));
        shot("popup-done", bg);
        cs.set_all_ok(false);
        cs.set_result_title(s("Converted 2 of 3 files"));
        cs.set_result_subtitle(s("1 file couldn't be converted"));
        cs.set_results(ModelRc::new(VecModel::from(vec![
            ResultItem { name: s("a.png"), path: s("/tmp/a.png"), ok: true, detail: s("") },
            ResultItem { name: s("b.png"), path: s("/tmp/b.png"), ok: true, detail: s("") },
            ResultItem { name: s("c.heic"), path: s(""), ok: false, detail: s("The file is damaged.") },
        ])));
        shot("popup-done-partial", bg);

        cs.set_error_title(s("Couldn't convert “Quarterly report.pdf”"));
        cs.set_error_message(s("This conversion needs LibreOffice, which isn't installed."));
        cs.set_error_action(s("Open Dependencies"));
        cs.set_phase(s("error"));
        shot("popup-error", bg);

        cs.set_empty_detail(s("Select files in Files, then press Super+Shift+C — or choose files here."));
        cs.set_suggestion(s("Use 3 files selected in Files"));
        cs.set_phase(s("empty"));
        shot("popup-empty", bg);
        popup.hide().unwrap();

        let settings = SettingsWindow::new().unwrap();
        let sadapter = fake.windows.borrow().last().unwrap().clone();
        settings.global::<Theme>().set_dark(dark);
        let p = settings.global::<Prefs>();
        p.set_version(s(env!("CARGO_PKG_VERSION")));
        p.set_install_method(s("installed from a .deb package"));
        p.set_repository(s(nutshell_core::branding::REPOSITORY));
        p.set_author_url(s(nutshell_core::branding::AUTHOR_URL));
        p.set_update_status(s("You're on the latest version."));
        p.set_shortcut_backend(s("Registered with the desktop — works even when Nutshell isn't running"));
        p.set_shortcut_ok(true);
        p.set_environment(s("zorin / GNOME · Wayland session"));
        p.set_tools(ModelRc::new(VecModel::from(vec![
            ToolRow { name: s("LibreOffice"), installed: true, version: s("24.2.7.2"), path: s("/usr/bin/soffice"), routes: 120, ..Default::default() },
            ToolRow { name: s("FFmpeg"), installed: false, command: s("sudo apt install ffmpeg"), routes: 60, examples: s("MP4 → WebM, WAV → MP3"), ..Default::default() },
        ])));
        p.set_fm_name(s("Files (Nautilus)"));
        p.set_fm_active(true);
        p.set_fm_installed_where(s("system"));
        p.set_fm_prerequisites(true);
        p.set_fm_message(s("Select files in Files and press Super+Shift+C."));
        p.set_tools_ready(1);
        let rows = vec![
            HistoryRow { id: 1, when: s("2 min ago"), name: s("Quarterly report.pdf"), route: s("PDF → PNG · 12 files in “Quarterly report PNG”"), ok: true, has_output: true, ..Default::default() },
            HistoryRow { id: 2, when: s("1 hour ago"), name: s("Team offsite.pptx"), route: s("PPTX → PDF · Team offsite.pdf"), ok: true, has_output: true, ..Default::default() },
            HistoryRow { id: 3, when: s("Yesterday 14:02"), name: s("budget.xlsx"), route: s("XLSX → CSV"), ok: false, detail: s("The file is password-protected."), ..Default::default() },
            HistoryRow { id: 4, when: s("Yesterday 09:15"), name: s("interview.wav"), route: s("WAV → MP3 · interview.mp3"), ok: true, has_output: true, ..Default::default() },
            HistoryRow { id: 5, when: s("Mon 18:40"), name: s("holiday-photo.heic"), route: s("HEIC → JPG"), ok: false, cancelled: true, detail: s("Cancelled"), ..Default::default() },
        ];
        let set_history = |rows: &[HistoryRow]| {
            p.set_history(ModelRc::new(VecModel::from(rows.to_vec())));
            p.set_history_total(rows.len() as i32);
            p.set_history_matches(rows.len() as i32);
        };
        set_history(&rows);
        // the home view's command list, built by the real palette code
        let st = nutshell_core::settings::Settings::default();
        let families = nutshell_app::settings_ui::format_families();
        let palette = |query: &str, found: &[HistoryRow], banner: nutshell_app::palette::Banner| {
            let ctx = nutshell_app::palette::Ctx {
                version: env!("CARGO_PKG_VERSION"),
                shortcut: "Super+Shift+C",
                banner,
                found,
                history_total: rows.len() as u32,
                tools: (1, 2),
                settings: &st,
                output_folder: "",
                families: &families,
                repository: nutshell_core::branding::REPOSITORY,
                author_url: nutshell_core::branding::AUTHOR_URL,
            };
            p.set_palette(ModelRc::new(VecModel::from(nutshell_app::palette::items(&ctx, query))));
        };
        palette("", &[], nutshell_app::palette::Banner::None);
        settings.show().unwrap();
        for tab in ["overview", "history", "general", "shortcut", "conversion", "dependencies", "about"] {
            settings.set_tab(s(tab));
            settings.invoke_scroll_top();
            render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-{tab}-{theme}.png"));
        }
        // other window sizes: the minimum and a large one
        for (tab, w, h) in [("overview", 640, 440), ("history", 640, 440), ("general", 640, 440), ("overview", 1100, 760)] {
            settings.set_tab(s(tab));
            settings.invoke_scroll_top();
            render(settings.window(), &sadapter, w, h, bg, &format!("{out}/settings-{tab}-{w}x{h}-{theme}.png"));
        }
        // searching from the home view
        settings.set_tab(s("overview"));
        settings.set_query(s("pdf"));
        palette("pdf", &rows[..2], nutshell_app::palette::Banner::None);
        render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-overview-search-{theme}.png"));
        settings.set_query(s(""));
        palette("", &[], nutshell_app::palette::Banner::Update { latest: "2.3.0".into(), current: "2.2.0".into() });
        settings.invoke_scroll_top();
        render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-overview-update-{theme}.png"));
        palette("", &[], nutshell_app::palette::Banner::None);
        // searching history
        settings.set_tab(s("history"));
        p.set_history_query(s("report"));
        settings.set_query(s("report"));
        p.set_history(ModelRc::new(VecModel::from(vec![rows[0].clone()])));
        p.set_history_matches(1);
        render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-history-search-{theme}.png"));
        p.set_history_query(s(""));
        settings.set_query(s(""));
        // empty states
        set_history(&[]);
        for tab in ["overview", "history"] {
            settings.set_tab(s(tab));
            render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-{tab}-empty-{theme}.png"));
        }
        set_history(&rows);
        // shortcut problems: manual setup with a conflict, and recording
        p.set_shortcut_ok(false);
        p.set_manual_mode(true);
        p.set_shortcut_backend(s("This desktop doesn't support global shortcuts for apps"));
        p.set_manual_command(s("/usr/bin/nutshell --invoke"));
        p.set_conflicts(ModelRc::new(VecModel::from(vec![ConflictRow { source: s("GNOME"), action: s("Screenshot"), system: true }])));
        settings.set_tab(s("shortcut"));
        render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-shortcut-manual-{theme}.png"));
        p.set_conflicts(ModelRc::new(VecModel::from(Vec::<ConflictRow>::new())));
        p.set_manual_mode(false);
        p.set_shortcut_ok(true);
        p.set_shortcut_backend(s("Registered with the desktop — works even when Nutshell isn't running"));
        p.set_recording(true);
        p.set_recorded(s("Ctrl+Alt+…"));
        render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-shortcut-recording-{theme}.png"));
        p.set_recording(false);
        p.set_recorded(s(""));
        // an update was installed over the running version
        settings.set_tab(s("about"));
        p.set_restart_pending(true);
        p.set_update_available(true);
        p.set_update_button(s("Restart Now"));
        p.set_update_status(s("Nutshell 2.2.0 is installed. Restart Nutshell to start using it (this window is still running 2.1.0)."));
        render(settings.window(), &sadapter, 820, 580, bg, &format!("{out}/settings-about-restart-{theme}.png"));
        p.set_restart_pending(false);
        p.set_update_available(false);
        p.set_update_button(s("Check for Updates"));
        p.set_update_status(s("You're on the latest version."));
        settings.hide().unwrap();
    }
}
