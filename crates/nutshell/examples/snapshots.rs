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

    for dark in [false, true] {
        let theme = if dark { "dark" } else { "light" };
        let bg = if dark { [40, 44, 52] } else { [120, 140, 170] };

        let popup = PopupWindow::new().unwrap();
        let adapter = fake.windows.borrow().last().unwrap().clone();
        popup.global::<Theme>().set_dark(dark);
        popup.set_appear(true);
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
        cs.set_popular(ModelRc::new(VecModel::from(
            ["PNG", "JPG", "DOCX", "TXT"].iter().map(|l| Chip { id: s(&l.to_lowercase()), label: s(l) }).collect::<Vec<_>>(),
        )));
        let rows = vec![
            FormatRow { header: true, label: s("RECENT"), ..Default::default() },
            FormatRow { id: s("png"), label: s("PNG"), description: s("Portable Network Graphics"), available: true, recent: true, multi: true, category: s("image"), ..Default::default() },
            FormatRow { header: true, label: s("DOCUMENTS"), ..Default::default() },
            FormatRow { id: s("docx"), label: s("DOCX"), description: s("Word Document"), available: true, category: s("document"), ..Default::default() },
            FormatRow { id: s("odt"), label: s("ODT"), description: s("OpenDocument Text"), available: false, reason: s("Needs LibreOffice"), category: s("document"), ..Default::default() },
            FormatRow { id: s("txt"), label: s("TXT"), description: s("Plain Text"), available: true, category: s("document"), ..Default::default() },
            FormatRow { header: true, label: s("IMAGES"), ..Default::default() },
            FormatRow { id: s("jpg"), label: s("JPG"), description: s("JPEG Image"), available: true, multi: true, category: s("image"), ..Default::default() },
        ];
        cs.set_rows(ModelRc::new(VecModel::from(rows)));
        cs.set_available_count(14);
        cs.set_output_hint(s("Pages are saved in a new folder next to the original"));

        // ready, picker open
        cs.set_phase(s("ready"));
        cs.set_picker_open(true);
        cs.set_active_index(3);
        popup.show().unwrap();
        render(popup.window(), &adapter, 1000, 760, bg, &format!("{out}/popup-picker-{theme}.png"));

        // ready with selection + options
        cs.set_picker_open(false);
        cs.set_selected_id(s("png"));
        cs.set_selected_label(s("PNG"));
        cs.set_selected_description(s("Portable Network Graphics"));
        cs.set_show_pages(true);
        cs.set_page_placeholder(s("All 12 pages"));
        cs.set_show_dpi(true);
        cs.set_dpi(s("150"));
        cs.set_convert_label(s("Convert to PNG"));
        cs.set_can_convert(true);
        cs.set_conflict(s(""));
        render(popup.window(), &adapter, 1000, 760, bg, &format!("{out}/popup-ready-{theme}.png"));

        cs.set_running_title(s("Converting Quarterly report.pdf to PNG"));
        cs.set_stage(s("Rendering page 5 of 12"));
        cs.set_progress(0.42);
        cs.set_progress_known(true);
        cs.set_phase(s("running"));
        render(popup.window(), &adapter, 1000, 760, bg, &format!("{out}/popup-running-{theme}.png"));

        cs.set_all_ok(true);
        cs.set_can_open(true);
        cs.set_result_title(s("Converted to PNG"));
        cs.set_result_subtitle(s("12 files in “Quarterly report PNG”"));
        cs.set_phase(s("done"));
        render(popup.window(), &adapter, 1000, 760, bg, &format!("{out}/popup-done-{theme}.png"));

        cs.set_error_title(s("Couldn't convert “Quarterly report.pdf”"));
        cs.set_error_message(s("This conversion needs LibreOffice, which isn't installed."));
        cs.set_error_action(s("Open Dependencies"));
        cs.set_phase(s("error"));
        render(popup.window(), &adapter, 1000, 760, bg, &format!("{out}/popup-error-{theme}.png"));

        cs.set_empty_detail(s("Select files in Files, then press Super+Shift+C — or choose files here."));
        cs.set_suggestion(s("Use 3 files selected in Files (Nautilus)"));
        cs.set_phase(s("empty"));
        render(popup.window(), &adapter, 1000, 760, bg, &format!("{out}/popup-empty-{theme}.png"));
        popup.hide().unwrap();

        let settings = SettingsWindow::new().unwrap();
        let sadapter = fake.windows.borrow().last().unwrap().clone();
        settings.global::<Theme>().set_dark(dark);
        let p = settings.global::<Prefs>();
        p.set_version(s("1.0.0"));
        p.set_install_method(s("installed from a .deb package"));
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
        p.set_history(ModelRc::new(VecModel::from(vec![
            HistoryRow { id: 1, when: s("2 min ago"), name: s("Quarterly report.pdf"), route: s("PDF → PNG · 12 files in “Quarterly report PNG”"), ok: true, has_output: true, ..Default::default() },
            HistoryRow { id: 2, when: s("Yesterday 14:02"), name: s("budget.xlsx"), route: s("XLSX → CSV"), ok: false, detail: s("The file is password-protected."), ..Default::default() },
        ])));
        p.set_history_total(2);
        settings.show().unwrap();
        for tab in ["general", "shortcut", "conversion", "dependencies", "history", "about"] {
            settings.set_tab(s(tab));
            render(settings.window(), &sadapter, 920, 660, bg, &format!("{out}/settings-{tab}-{theme}.png"));
        }
        settings.hide().unwrap();
    }
}
