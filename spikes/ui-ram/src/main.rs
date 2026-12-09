// RAM spike: an egui window with a table of 300 rows and a 1,000-point line chart, like the Timeline screen.
#![windows_subsystem = "windows"]
fn main() -> eframe::Result {
    let pts: Vec<f32> = (0..1000).map(|i| 170.0 - (i as f32 / 100.0).sin() * 3.0).collect();
    eframe::run_native("WinWatch RAM spike", eframe::NativeOptions::default(), Box::new(|_| Ok(Box::new(App(pts)))))
}
struct App(Vec<f32>);
impl eframe::App for App {
    fn ui(&mut self, ui: &mut eframe::egui::Ui, _: &mut eframe::Frame) {
        eframe::egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Timeline");
            let (resp, painter) = ui.allocate_painter(eframe::egui::vec2(ui.available_width(), 200.0), eframe::egui::Sense::hover());
            let r = resp.rect;
            let line: Vec<_> = self.0.iter().enumerate().map(|(i, v)| eframe::egui::pos2(r.left() + r.width() * i as f32 / 1000.0, r.bottom() - (v - 165.0) * 20.0)).collect();
            painter.add(eframe::egui::Shape::line(line, eframe::egui::Stroke::new(1.5, eframe::egui::Color32::LIGHT_BLUE)));
            eframe::egui::ScrollArea::vertical().show(ui, |ui| {
                for i in 0..300 {
                    ui.horizontal(|ui| { ui.label(format!(r"C:\Users\me\Downloads\file-{i}.iso")); ui.label(format!("{} MB", i * 7)); let _ = ui.button("Delete"); });
                }
            });
        });
    }
}
